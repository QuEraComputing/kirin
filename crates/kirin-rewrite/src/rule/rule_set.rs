use kirin_ir::{BuilderStageInfo, Dialect, StageInfo};
use kirin_wildcard::{PatternLanguage, PatternRule};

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
/// statement. A pattern rule is only tried at a statement of its root op's
/// kind.
pub struct RuleSet<L: Dialect> {
    patterns: StageInfo<PatternLanguage<L>>,
    rules: Vec<Rule<L>>,
}

impl<L: Dialect> RuleSet<L> {
    /// A rule set over the patterns in `patterns`. Add its rules with
    /// [`RuleSet::add_pattern_rule`].
    pub fn new(patterns: StageInfo<PatternLanguage<L>>) -> Self {
        Self {
            patterns,
            rules: Vec::new(),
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
        self.rules.push(Rule::Statement(rule.boxed(|build| {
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
        self.rules.push(Rule::Block(rule.boxed(|build| {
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

    /// The rules, in the order they are tried.
    pub(crate) fn rules(&self) -> &[Rule<L>] {
        &self.rules
    }

    /// Whether any rule is a native statement or block rule.
    pub(crate) fn has_native_rules(&self) -> bool {
        self.rules
            .iter()
            .any(|rule| !matches!(rule, Rule::Pattern(_)))
    }

    /// The stage the rules' patterns live in.
    pub fn patterns(&self) -> &StageInfo<PatternLanguage<L>> {
        &self.patterns
    }
}
