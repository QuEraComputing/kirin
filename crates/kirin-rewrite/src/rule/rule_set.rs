use kirin_ir::{BuilderStageInfo, Dialect, GetInfo, StageInfo, StmtEquivalence};
use kirin_wildcard::{PatternLanguage, PatternRule};
use rustc_hash::FxHashMap;

use super::{BlockRule, CheckedRule, NativeRule, RuleError, RuleErrorKind, StatementRule};

/// A rule of a [`RuleSet`]: a checked pattern or a native rule's recipe.
pub(crate) enum Rule<L: Dialect> {
    Pattern(CheckedRule<L>),
    Statement(NativeRule<dyn StatementRule<L>>),
    Block(NativeRule<dyn BlockRule<L>>),
}

/// The rules one driver run tries, in order, with the stage holding their
/// patterns.
///
/// Declarative rules (patterns) and native rules (written in Rust, see
/// [`StatementRule`] and [`BlockRule`]) share one list: the order rules are
/// added in, of either kind, is the order the driver tries them at each
/// statement. A pattern rule is only tried at a statement of its root's
/// kind: the set keeps, for each kind, the rules to try at a statement of
/// that kind, so the driver never looks at the others.
pub struct RuleSet<L: StmtEquivalence> {
    patterns: StageInfo<PatternLanguage<L>>,
    rules: Vec<Rule<L>>,
    /// For each root kind of a pattern rule, the positions in `rules` of the
    /// rules to try at a statement of that kind, in order: the pattern rules
    /// of that kind and every native rule.
    by_kind: FxHashMap<L::Kind, Vec<usize>>,
    /// The positions in `rules` of the native rules, in order. Native rules
    /// apply to every statement, so they are also in each kind's list; for a
    /// statement whose kind no pattern rule has, this is the whole list to
    /// try.
    natives: Vec<usize>,
}

impl<L: StmtEquivalence> RuleSet<L> {
    /// A rule set over the patterns in `patterns`. Add its rules with
    /// [`RuleSet::add_pattern_rule`].
    pub fn new(patterns: StageInfo<PatternLanguage<L>>) -> Self {
        Self {
            patterns,
            rules: Vec::new(),
            by_kind: FxHashMap::default(),
            natives: Vec::new(),
        }
    }

    /// Build every pattern with `build`, which returns the rules in the order
    /// to try them, then add them all.
    ///
    /// `build` is typically a list of `#[rewrite_rule]` functions:
    /// `|stage| vec![double_neg(stage), dead_neg(stage)]`.
    pub fn build<R: Into<PatternRule<L>>>(
        build: impl FnOnce(&mut BuilderStageInfo<PatternLanguage<L>>) -> Vec<R>,
    ) -> Result<Self, RuleError> {
        let mut stage = BuilderStageInfo::default();
        let rules = build(&mut stage);
        let stage = stage.finalize().map_err(|error| RuleError {
            rule: None,
            kind: RuleErrorKind::Finalize(error),
        })?;
        let mut set = Self::new(stage);
        for rule in rules {
            set.add_pattern_rule(rule)?;
        }
        Ok(set)
    }

    /// Check `rule`'s pattern and add it as the last rule to try.
    pub fn add_pattern_rule(
        &mut self,
        rule: impl Into<PatternRule<L>>,
    ) -> Result<&mut Self, RuleError> {
        let rule = CheckedRule::new(&self.patterns, rule.into())?;
        let PatternLanguage::Stmt(root) = rule.root().expect_info(&self.patterns).definition()
        else {
            unreachable!("CheckedRule::new checks that the root is a statement of the language")
        };
        // A kind's list starts with the native rules added before it.
        let natives = &self.natives;
        self.by_kind
            .entry(root.kind())
            .or_insert_with(|| natives.clone())
            .push(self.rules.len());
        self.rules.push(Rule::Pattern(rule));
        Ok(self)
    }

    /// Add a native statement rule as the last rule to try. `build` makes a
    /// new copy of the rule, and the driver calls it at the start of every
    /// sweep. `name` identifies the rule in errors.
    pub fn add_statement_rule<R: StatementRule<L> + 'static>(
        &mut self,
        name: impl Into<String>,
        build: impl Fn() -> R + 'static,
    ) -> &mut Self {
        self.push_native(Rule::Statement(NativeRule::new(
            name.into(),
            Box::new(move || Box::new(build())),
        )));
        self
    }

    /// Add a native block rule as the last rule to try. `build` makes a new
    /// copy of the rule, and the driver calls it for every block. `name`
    /// identifies the rule in errors.
    pub fn add_block_rule<R: BlockRule<L> + 'static>(
        &mut self,
        name: impl Into<String>,
        build: impl Fn() -> R + 'static,
    ) -> &mut Self {
        self.push_native(Rule::Block(NativeRule::new(
            name.into(),
            Box::new(move || Box::new(build())),
        )));
        self
    }

    /// Add the native `rule` as the last rule to try, at a statement of any
    /// kind.
    fn push_native(&mut self, rule: Rule<L>) {
        let position = self.rules.len();
        self.natives.push(position);
        // A native rule runs at a statement of any kind, so every kind's list
        // gets it, in set order, and a visit walks just one list.
        for rules in self.by_kind.values_mut() {
            rules.push(position);
        }
        self.rules.push(rule);
    }

    /// The rules, in the order they are tried.
    pub(crate) fn rules(&self) -> &[Rule<L>] {
        &self.rules
    }

    /// The positions in [`Self::rules`] of the rules to try at a statement
    /// of kind `kind`, in order.
    pub(crate) fn rules_for(&self, kind: L::Kind) -> &[usize] {
        self.by_kind.get(&kind).unwrap_or(&self.natives)
    }

    /// Whether any rule is a native statement or block rule.
    pub(crate) fn has_native_rules(&self) -> bool {
        !self.natives.is_empty()
    }

    /// The stage the rules' patterns live in.
    pub fn patterns(&self) -> &StageInfo<PatternLanguage<L>> {
        &self.patterns
    }
}
