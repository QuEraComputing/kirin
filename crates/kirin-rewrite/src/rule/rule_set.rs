use kirin_ir::{BuilderStageInfo, Dialect, Embed, GetInfo, StageInfo, StatementEquivalence};
use kirin_wildcard::{PatternLanguage, PatternRule};
use rustc_hash::FxHashMap;

use super::native::Recipe;
use super::{BlockRule, CheckedRule, NativeRule, RuleError, RuleErrorKind, StatementRule};
use kirin_database::{AnalysisCache, Requirement};

/// A rule of a [`RuleSet`]: a checked pattern or a native rule's recipe.
pub(crate) enum Rule<L: Dialect> {
    Pattern(CheckedRule<L>),
    Statement(NativeRule<Recipe<dyn StatementRule<L>>>),
    Block(NativeRule<Recipe<dyn BlockRule<L>>>),
}

impl<L: Dialect> Rule<L> {
    /// The rule's name, used in errors.
    pub(crate) fn name(&self) -> &str {
        match self {
            Rule::Pattern(rule) => rule.name(),
            Rule::Statement(native) => native.name(),
            Rule::Block(native) => native.name(),
        }
    }

    /// The analysis results the rule reads. Pattern rules read none.
    pub(crate) fn requirements(&self) -> &[Requirement] {
        match self {
            Rule::Pattern(_) => &[],
            Rule::Statement(native) => native.requirements(),
            Rule::Block(native) => native.requirements(),
        }
    }
}

/// The rules one driver run tries, in order, with the stage holding their
/// patterns.
///
/// Declarative rules (patterns) and native rules (written in Rust, see
/// [`StatementRule`] and [`BlockRule`]) share one list: the order rules are
/// added in, of either kind, is the order the driver tries them at each
/// statement. A pattern rule is only tried at a statement of its root's
/// kind, and so is a native rule added with declared root kinds; a native
/// rule added without them is tried at every statement. The set keeps, for
/// each kind, the rules to try at a statement of that kind, so the driver
/// never looks at the others.
pub struct RuleSet<L: StatementEquivalence> {
    patterns: StageInfo<PatternLanguage<L>>,
    rules: Vec<Rule<L>>,
    /// For each kind some rule is declared for, the positions in `rules` of
    /// the rules to try at a statement of that kind, in order: the pattern
    /// rules rooted at that kind, the native rules declaring it, and every
    /// native rule without declared kinds.
    by_kind: FxHashMap<L::Kind, Vec<usize>>,
    /// The positions in `rules` of the native rules without declared kinds,
    /// in order. They apply to every statement, so they are also in each
    /// kind's list; for a statement of a kind no rule is declared for, this
    /// is the whole list to try.
    natives: Vec<usize>,
    /// Whether any rule is a native rule, with declared kinds or without.
    native_rules_present: bool,
}

impl<L: StatementEquivalence> RuleSet<L> {
    /// A rule set over the patterns in `patterns`. Add its rules with
    /// [`RuleSet::add_pattern_rule`].
    pub fn new(patterns: StageInfo<PatternLanguage<L>>) -> Self {
        Self {
            patterns,
            rules: Vec::new(),
            by_kind: FxHashMap::default(),
            natives: Vec::new(),
            native_rules_present: false,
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
        let PatternLanguage::Statement(root) = rule.root().expect_info(&self.patterns).definition()
        else {
            unreachable!("CheckedRule::new checks that the root is a statement of the language")
        };
        let position = self.rules.len();
        self.file_under(root.kind(), position);
        self.rules.push(Rule::Pattern(rule));
        Ok(self)
    }

    /// Add a native statement rule as the last rule to try. The driver
    /// builds a fresh copy of it with its recipe at the start of every sweep.
    pub fn add_statement_rule<F, R>(&mut self, rule: NativeRule<F>) -> &mut Self
    where
        F: Fn(&AnalysisCache) -> R + 'static,
        R: StatementRule<L> + 'static,
    {
        self.push_native(Rule::Statement(rule.boxed(|build| {
            Box::new(move |cache: &AnalysisCache| -> Box<dyn StatementRule<L>> {
                Box::new(build(cache))
            })
        })));
        self
    }

    /// Add a native block rule as the last rule to try. The driver builds a
    /// fresh copy of it with its recipe for every block.
    pub fn add_block_rule<F, R>(&mut self, rule: NativeRule<F>) -> &mut Self
    where
        F: Fn(&AnalysisCache) -> R + 'static,
        R: BlockRule<L> + 'static,
    {
        self.push_native(Rule::Block(rule.boxed(|build| {
            Box::new(move |cache: &AnalysisCache| -> Box<dyn BlockRule<L>> {
                Box::new(build(cache))
            })
        })));
        self
    }

    /// Every rule's [declared](NativeRule::requires) analysis results, in
    /// rule order, for [`Database::run_pass`](kirin_database::Database::run_pass),
    /// read from the rules as the caller iterates. A result two rules read is
    /// listed twice; computing it the second time is a cache hit.
    pub fn required(&self) -> impl Iterator<Item = Requirement> + '_ {
        self.rules
            .iter()
            .flat_map(|rule| rule.requirements())
            .cloned()
    }

    /// Add a native statement rule as the last rule to try, at statements of
    /// the kinds in `kinds` only. A kind is `L`'s or that of a statement `L`
    /// wraps, at any depth: `[IfKind]` declares `scf.if` in a language
    /// wrapping `StructuredControlFlow`. Fails with
    /// [`RuleErrorKind::NoRootKinds`] if `kinds` is empty: a rule for every
    /// statement is added with [`Self::add_statement_rule`].
    pub fn add_statement_rule_for<K, Route, F, R>(
        &mut self,
        kinds: impl IntoIterator<Item = K>,
        rule: NativeRule<F>,
    ) -> Result<&mut Self, RuleError>
    where
        K: Embed<L::Kind, Route>,
        F: Fn(&AnalysisCache) -> R + 'static,
        R: StatementRule<L> + 'static,
    {
        let rule = Rule::Statement(rule.boxed(|build| {
            Box::new(move |cache: &AnalysisCache| -> Box<dyn StatementRule<L>> {
                Box::new(build(cache))
            })
        }));
        self.push_native_for(kinds.into_iter().map(Embed::embed), rule)?;
        Ok(self)
    }

    /// Add a native block rule as the last rule to try, at statements of the
    /// kinds in `kinds` only, the owners of the blocks it is handed. A kind
    /// is given as for [`Self::add_statement_rule_for`]. Fails with
    /// [`RuleErrorKind::NoRootKinds`] if `kinds` is empty: a rule for every
    /// statement is added with [`Self::add_block_rule`].
    pub fn add_block_rule_for<K, Route, F, R>(
        &mut self,
        kinds: impl IntoIterator<Item = K>,
        rule: NativeRule<F>,
    ) -> Result<&mut Self, RuleError>
    where
        K: Embed<L::Kind, Route>,
        F: Fn(&AnalysisCache) -> R + 'static,
        R: BlockRule<L> + 'static,
    {
        let rule = Rule::Block(rule.boxed(|build| {
            Box::new(move |cache: &AnalysisCache| -> Box<dyn BlockRule<L>> {
                Box::new(build(cache))
            })
        }));
        self.push_native_for(kinds.into_iter().map(Embed::embed), rule)?;
        Ok(self)
    }

    /// Add `position` to the list of `kind`.
    fn file_under(&mut self, kind: L::Kind, position: usize) {
        // A new list starts with the native rules without declared kinds
        // added so far, which also run at statements of this kind.
        let natives = &self.natives;
        let rules = self.by_kind.entry(kind).or_insert_with(|| natives.clone());
        // A kind declared twice for one rule is filed once.
        if rules.last() != Some(&position) {
            rules.push(position);
        }
    }

    /// Add the native `rule` as the last rule to try, at statements of the
    /// kinds in `kinds`.
    fn push_native_for(
        &mut self,
        kinds: impl IntoIterator<Item = L::Kind>,
        rule: Rule<L>,
    ) -> Result<(), RuleError> {
        let position = self.rules.len();
        let mut declared = false;
        for kind in kinds {
            declared = true;
            self.file_under(kind, position);
        }
        if !declared {
            return Err(RuleError {
                rule: Some(rule.name().to_string()),
                kind: RuleErrorKind::NoRootKinds,
            });
        }
        self.native_rules_present = true;
        self.rules.push(rule);
        Ok(())
    }

    /// Add the native `rule` as the last rule to try, at a statement of any
    /// kind.
    fn push_native(&mut self, rule: Rule<L>) {
        let position = self.rules.len();
        self.native_rules_present = true;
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
        self.native_rules_present
    }

    /// The stage the rules' patterns live in.
    pub fn patterns(&self) -> &StageInfo<PatternLanguage<L>> {
        &self.patterns
    }
}
