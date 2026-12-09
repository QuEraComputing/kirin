use kirin_ir::walk::WalkResult;
use kirin_ir::{Block, Dialect, RewriteError, Rewriter, Statement};

use kirin_database::{AnalysisCache, AnalysisKind, Requirement};

/// A rule written in Rust, with no pattern, that the driver hands each
/// statement it visits, or each one of the kinds it was added for.
///
/// Add one with [`RuleSet::add_statement_rule`](crate::RuleSet::add_statement_rule),
/// or with [`RuleSet::add_statement_rule_for`](crate::RuleSet::add_statement_rule_for)
/// to run it only at statements of some kinds, as a [`NativeRule`] whose
/// recipe builds the rule from the analysis results its pass was given. The
/// driver builds a fresh rule every sweep, so anything the rule stores is
/// gone by the next sweep. Within a sweep, the rule may be handed the same
/// statement more than once, when an edit adds it back to the driver's
/// worklist, and anything it stored about the IR may have changed in
/// between.
pub trait StatementRule<L: Dialect> {
    /// Try the rule at `stmt`, editing through `rewriter`, and say how the
    /// driver goes on: `Interrupt` ends the sweep. The driver ignores `Skip`.
    fn apply(
        &mut self,
        rewriter: &mut Rewriter<'_, L>,
        stmt: Statement,
    ) -> Result<WalkResult, RewriteError>;
}

/// A rule written in Rust, with no pattern, that the driver hands each block
/// owned by a statement it visits, or by one of the kinds it was added for,
/// such as common-subexpression elimination.
///
/// Add one with [`RuleSet::add_block_rule`](crate::RuleSet::add_block_rule),
/// or with [`RuleSet::add_block_rule_for`](crate::RuleSet::add_block_rule_for)
/// to run it only on the blocks of statements of some kinds, as a
/// [`NativeRule`] whose recipe builds the rule from the analysis results its
/// pass was given. The driver builds a fresh rule for every block, so
/// anything the rule stores, such as a table of the expressions seen so far,
/// is gone by the next block.
///
/// The rule walks the block itself. It may edit the block's statements,
/// and redirect the uses of the block's values wherever they are, as
/// common-subexpression elimination does. It must not edit the owning
/// statement's other blocks: the driver does not check its edits, and only
/// skips a block that no longer exists when its turn comes.
pub trait BlockRule<L: Dialect> {
    /// Run the rule over `block`, editing through `rewriter`, and say how the
    /// driver goes on: `Interrupt` ends the sweep. The driver ignores `Skip`.
    fn apply(
        &mut self,
        rewriter: &mut Rewriter<'_, L>,
        block: Block,
    ) -> Result<WalkResult, RewriteError>;
}

/// The recipe of a native rule as a [`RuleSet`](crate::RuleSet) holds it:
/// builds a fresh, boxed rule from the analysis results its pass was given.
pub(crate) type Recipe<R> = Box<dyn Fn(&AnalysisCache) -> Box<R>>;

/// A native rule to add to a [`RuleSet`](crate::RuleSet): its name, used in
/// errors, its recipe `build`, which makes a fresh rule from the analysis
/// results the pass was given, and the results the recipe reads.
///
/// ```ignore
/// rules.add_statement_rule(
///     NativeRule::new("fold", move |cache| Fold::new(cache.get::<Facts>(&stage)))
///         .requires::<Facts>(stage),
/// );
/// ```
///
/// Whether it is a statement or a block rule depends on the trait the
/// recipe's rule implements: add it with
/// [`add_statement_rule`](crate::RuleSet::add_statement_rule) or
/// [`add_block_rule`](crate::RuleSet::add_block_rule), or their `_for` forms
/// to run it only at statements of some kinds.
pub struct NativeRule<F> {
    name: String,
    build: F,
    requirements: Vec<Requirement>,
}

impl<F> NativeRule<F> {
    /// A rule named `name`, built by `build`, reading no analysis results.
    pub fn new<R>(name: impl Into<String>, build: F) -> Self
    where
        F: Fn(&AnalysisCache) -> R,
    {
        Self {
            name: name.into(),
            build,
            requirements: Vec::new(),
        }
    }

    /// Declare that the recipe reads analysis `A`'s result for `key`, so
    /// that [`RuleSet::required`](crate::RuleSet::required) lists it and a
    /// pass computes it first. A recipe that reads several results declares
    /// each.
    pub fn requires<A: AnalysisKind>(mut self, key: A::Key) -> Self {
        self.requirements.push(Requirement::of::<A>(key));
        self
    }

    /// The same rule, with its recipe turned into a [`Recipe`] by `boxed`.
    pub(crate) fn boxed<R: ?Sized>(
        self,
        boxed: impl FnOnce(F) -> Recipe<R>,
    ) -> NativeRule<Recipe<R>> {
        NativeRule {
            name: self.name,
            build: boxed(self.build),
            requirements: self.requirements,
        }
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn requirements(&self) -> &[Requirement] {
        &self.requirements
    }
}

impl<R: ?Sized> NativeRule<Recipe<R>> {
    /// A fresh rule, built by the recipe from `cache`.
    pub(crate) fn build(&self, cache: &AnalysisCache) -> Box<R> {
        (self.build)(cache)
    }
}
