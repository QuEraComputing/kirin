use crate::comptime::CompileTimeValue;

// TODO: use Cow<'a, str> for name to avoid allocations in some cases

pub trait HasArguments<'a> {
    type Iter: Iterator<Item = &'a crate::SSAValue>;
    fn arguments(&'a self) -> Self::Iter;
}

pub trait HasArgumentsMut<'a> {
    type IterMut: Iterator<Item = &'a mut crate::SSAValue>;
    fn arguments_mut(&'a mut self) -> Self::IterMut;
}

pub trait HasResults<'a> {
    type Iter: Iterator<Item = &'a crate::ResultValue>;
    fn results(&'a self) -> Self::Iter;
}

pub trait HasResultsMut<'a> {
    type IterMut: Iterator<Item = &'a mut crate::ResultValue>;
    fn results_mut(&'a mut self) -> Self::IterMut;
}

/// Stage-local symbol attributes, in a stable order, including wrapped
/// statements.
///
/// `#[derive(Dialect)]` collects `Symbol`, `Option<Symbol>` and `Vec<Symbol>`
/// fields and delegates through `#[wraps]`. A `Symbol` nested in any other
/// field type, such as a tuple, `Box` or custom attribute struct, is not
/// listed, so cross-stage comparisons see its raw id. Handwritten dialects
/// must expose every symbol attribute here.
pub trait HasSymbols<'a> {
    type Iter: Iterator<Item = &'a crate::Symbol>;
    fn symbols(&'a self) -> Self::Iter;
}

/// Mutable access to the same symbol attributes as [`HasSymbols`], in the
/// same order. This allows cross-stage comparisons to normalize a clone's IDs.
pub trait HasSymbolsMut<'a> {
    type IterMut: Iterator<Item = &'a mut crate::Symbol>;
    fn symbols_mut(&'a mut self) -> Self::IterMut;
}

pub trait HasBlocks<'a> {
    type Iter: Iterator<Item = &'a crate::Block>;
    fn blocks(&'a self) -> Self::Iter;
}

pub trait HasBlocksMut<'a> {
    type IterMut: Iterator<Item = &'a mut crate::Block>;
    fn blocks_mut(&'a mut self) -> Self::IterMut;
}

pub trait HasSuccessors<'a> {
    type Iter: Iterator<Item = &'a crate::Successor>;
    fn successors(&'a self) -> Self::Iter;
}

pub trait HasSuccessorsMut<'a> {
    type IterMut: Iterator<Item = &'a mut crate::Successor>;
    fn successors_mut(&'a mut self) -> Self::IterMut;
}

pub trait HasCFG<'a> {
    type Iter: Iterator<Item = &'a crate::CFG>;
    fn cfgs(&'a self) -> Self::Iter;
}

pub trait HasCFGMut<'a> {
    type IterMut: Iterator<Item = &'a mut crate::CFG>;
    fn cfgs_mut(&'a mut self) -> Self::IterMut;
}

pub trait HasDigraphs<'a> {
    type Iter: Iterator<Item = &'a crate::DiGraph>;
    fn digraphs(&'a self) -> Self::Iter;
}

pub trait HasDigraphsMut<'a> {
    type IterMut: Iterator<Item = &'a mut crate::DiGraph>;
    fn digraphs_mut(&'a mut self) -> Self::IterMut;
}

pub trait HasUngraphs<'a> {
    type Iter: Iterator<Item = &'a crate::UnGraph>;
    fn ungraphs(&'a self) -> Self::Iter;
}

pub trait HasUngraphsMut<'a> {
    type IterMut: Iterator<Item = &'a mut crate::UnGraph>;
    fn ungraphs_mut(&'a mut self) -> Self::IterMut;
}

pub trait IsTerminator {
    fn is_terminator(&self) -> bool;
}

pub trait IsConstant {
    fn is_constant(&self) -> bool;
}

/// Strong purity contract used by semantics-informed rewrites.
///
/// `true` means the statement has no observable behavior except through its
/// SSA results and is referentially transparent: equal statement kind,
/// semantic attributes, and operand values produce interchangeable results.
/// Consequently an instance may be erased when all of its results are
/// unobservable and may participate in common-subexpression elimination.
/// Nondeterminism, hidden-state reads, defined errors, and divergence require
/// `false`. Dialect authors are responsible for classifying their statements
/// according to the dialect's semantics.
///
/// This is distinct from [`IsSpeculatable`], which governs whether a
/// statement may be moved or evaluated earlier.
pub trait IsPure {
    fn is_pure(&self) -> bool;
}

pub trait IsSpeculatable {
    fn is_speculatable(&self) -> bool;
}

pub trait IsEdge {
    fn is_edge(&self) -> bool;
}

/// The operands a branch-like statement forwards to each successor's block
/// arguments, after MLIR's `BranchOpInterface`.
///
/// `index` is a successor position in [`HasSuccessors::successors`] order.
/// A branch returns `Some` for every successor position, an empty list when
/// it forwards no operands, so rewrites can add and remove block arguments
/// on any edge. Both methods return `None` only when the statement is not a
/// branch or `index` is out of range.
///
/// `#[derive(Dialect)]` generates an implementation that forwards through
/// `#[wraps]` variants and returns `None` otherwise. It rejects a statement
/// with a successor, because it cannot tell which field holds that
/// successor's operands. A dialect with branches gives each successor a
/// `Vec<SSAValue>` field for its operands, marks itself
/// `#[kirin(branch_statement)]`, and implements this trait by hand, returning
/// those fields.
pub trait BranchStatement {
    fn successor_operands(&self, index: usize) -> Option<&[crate::SSAValue]>;
    fn successor_operands_mut(&mut self, index: usize) -> Option<&mut Vec<crate::SSAValue>>;
}

/// An operation whose result `i` is operand `i` of the yield ending each of
/// its bodies, such as `scf.if` and `scf.for`.
///
/// Lets a pass drop results nothing needs without knowing the dialect: it
/// rebuilds the operation with [`without_results`](Self::without_results), the
/// yields with [`without_yielded`](Self::without_yielded), and removes the
/// matching body arguments, which
/// [`results_from_yields`](Self::results_from_yields) locates. Remove those
/// arguments from the highest index down: each removal renumbers the
/// arguments after it.
///
/// `#[derive(Dialect)]` generates an implementation that forwards through
/// `#[wraps]` variants and returns `None` otherwise. A dialect with such
/// operations marks itself `#[kirin(yields_into_results)]` and implements this
/// trait by hand.
pub trait YieldsIntoResults: Sized {
    /// Return this operation without the results at `dropped` and what is
    /// paired with them (for a loop, the initial values), or `None` if this is
    /// not such an operation.
    fn without_results(&self, dropped: &[usize]) -> Option<Self>;

    /// Return this yield without the values at `dropped`, or `None` if this is
    /// not a yield.
    fn without_yielded(&self, dropped: &[usize]) -> Option<Self>;

    /// Return where this operation's bodies receive its results back, or
    /// `None` if its results do not come from yields, as for a yield itself.
    fn results_from_yields(&self) -> Option<ResultsFromYields>;
}

/// Where an operation whose results come from its bodies' yields passes them
/// back into its bodies; see [`YieldsIntoResults::results_from_yields`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResultsFromYields {
    /// The index, in each body's arguments, of the argument that receives
    /// result 0's value on the next iteration: `None` if the bodies receive
    /// no values back, as for `scf.if`, and `Some(1)` for `scf.for`, whose
    /// first argument is the induction variable.
    pub first_carried_arg: Option<usize>,
}

/// The base trait that all dialects must implement.
///
/// Every dialect carries the full set of IR accessor and property traits as
/// supertraits. Most dialects only use a subset of these (returning empty
/// iterators for the rest), but requiring them all here means downstream code
/// can rely on a single `Dialect` bound instead of enumerating individual
/// capabilities. The `#[derive(Dialect)]` macro generates all required impls
/// automatically, so dialect authors pay no boilerplate cost.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not implement `Dialect`",
    note = "use `#[derive(Dialect)]` to generate the required IR accessor trait implementations"
)]
pub trait Dialect:
    crate::HasModuleSymbols
    + for<'a> HasArguments<'a>
    + for<'a> crate::HasArgumentFields<'a>
    + for<'a> HasResults<'a>
    + for<'a> crate::HasResultFields<'a>
    + for<'a> HasArgumentsMut<'a>
    + for<'a> HasResultsMut<'a>
    + for<'a> HasSymbols<'a>
    + for<'a> HasSymbolsMut<'a>
    + for<'a> HasBlocks<'a>
    + for<'a> HasBlocksMut<'a>
    + for<'a> HasSuccessors<'a>
    + for<'a> HasSuccessorsMut<'a>
    + for<'a> HasCFG<'a>
    + for<'a> HasCFGMut<'a>
    + for<'a> HasDigraphs<'a>
    + for<'a> HasDigraphsMut<'a>
    + for<'a> HasUngraphs<'a>
    + for<'a> HasUngraphsMut<'a>
    + IsTerminator
    + IsConstant
    + IsPure
    + IsSpeculatable
    + IsEdge
    + BranchStatement
    + YieldsIntoResults
    + Clone
    + PartialEq
    + std::fmt::Debug
{
    type Type: CompileTimeValue;

    /// How this dialect's signatures relate: which specializations fit an
    /// interface, which apply to a call, and which is more specific.
    ///
    /// `#[derive(Dialect)]` sets this from `#[kirin(signatures = ...)]` and
    /// defaults to [`ShapeSemantics`](crate::ShapeSemantics), which declares no
    /// order on types. A dialect whose types form a lattice opts in to
    /// [`LatticeSemantics`](crate::LatticeSemantics).
    type Signatures: crate::signature::SignatureSemantics<Self::Type>;

    /// Add this dialect's per-stage resource types. The derive implements
    /// `#[kirin(resources(Store, Table))]` and recurses through `#[wraps]`.
    /// Handwritten dialects without resources can use the empty default.
    fn register_resources(_schema: &mut crate::ResourceSchema) {}
}
