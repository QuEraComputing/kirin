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

/// Stage-local symbol attributes, in a stable order, including wrapped operations.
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
/// `true` means the operation has no observable behavior except through its
/// SSA results and is referentially transparent: equal operation kind,
/// semantic attributes, and operand values produce interchangeable results.
/// Consequently an instance may be erased when all of its results are
/// unobservable and may participate in common-subexpression elimination.
/// Nondeterminism, hidden-state reads, defined errors, and divergence require
/// `false`. Dialect authors are responsible for classifying their operations
/// according to the dialect's semantics.
///
/// This is distinct from [`IsSpeculatable`], which governs whether an
/// operation may be moved or evaluated earlier.
pub trait IsPure {
    fn is_pure(&self) -> bool;
}

pub trait IsSpeculatable {
    fn is_speculatable(&self) -> bool;
}

pub trait IsEdge {
    fn is_edge(&self) -> bool;
}

/// A length-changing edit to one successor's forwarded values.
/// Existing slots can be rewritten through [`HasArgumentsMut`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuccessorOperandEdit {
    /// Insert before `at`, or append at the current length.
    Insert { at: usize, value: crate::SSAValue },
    /// Delete the operand at `at` and shift the following values left.
    Remove { at: usize },
}

impl SuccessorOperandEdit {
    /// Apply the edit to a `Vec`-backed operand list, the storage most
    /// branch dialects use. On error the list is unchanged.
    pub fn apply_to_vec(
        self,
        list: &mut Vec<crate::SSAValue>,
    ) -> Result<(), SuccessorOperandEditError> {
        self.apply_to(list)
    }

    /// Apply the edit to a `SmallVec`-backed operand list. On error the list
    /// is unchanged.
    pub fn apply_to_smallvec<A: smallvec::Array<Item = crate::SSAValue>>(
        self,
        list: &mut smallvec::SmallVec<A>,
    ) -> Result<(), SuccessorOperandEditError> {
        self.apply_to(list)
    }

    /// The one bounds check shared by every growable storage.
    fn apply_to(self, list: &mut impl GrowableOperands) -> Result<(), SuccessorOperandEditError> {
        match self {
            SuccessorOperandEdit::Insert { at, value } if at <= list.len() => {
                list.insert(at, value)
            }
            SuccessorOperandEdit::Remove { at } if at < list.len() => list.remove(at),
            _ => return Err(SuccessorOperandEditError::IndexOutOfRange),
        }
        Ok(())
    }
}

/// Growable operand storage the shared edit helpers accept.
trait GrowableOperands {
    fn len(&self) -> usize;
    fn insert(&mut self, at: usize, value: crate::SSAValue);
    fn remove(&mut self, at: usize);
}

impl GrowableOperands for Vec<crate::SSAValue> {
    fn len(&self) -> usize {
        Vec::len(self)
    }
    fn insert(&mut self, at: usize, value: crate::SSAValue) {
        Vec::insert(self, at, value);
    }
    fn remove(&mut self, at: usize) {
        Vec::remove(self, at);
    }
}

impl<A: smallvec::Array<Item = crate::SSAValue>> GrowableOperands for smallvec::SmallVec<A> {
    fn len(&self) -> usize {
        smallvec::SmallVec::len(self)
    }
    fn insert(&mut self, at: usize, value: crate::SSAValue) {
        smallvec::SmallVec::insert(self, at, value);
    }
    fn remove(&mut self, at: usize) {
        smallvec::SmallVec::remove(self, at);
    }
}

/// Why [`BranchOp::edit_successor_operands`] left a definition unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuccessorOperandEditError {
    /// The statement forwards no operand list on that successor: it is not a
    /// branch, the successor index is out of range, or the edge carries none.
    NoOperands,
    /// The list has no position `at` (for insertion, `at` is past its end).
    IndexOutOfRange,
    /// The list exists but its storage cannot take this edit, e.g. a
    /// fixed-capacity slot that is already full.
    Unsupported,
}

/// The operands a branch-like statement forwards to each successor's block
/// arguments, after MLIR's `BranchOpInterface`.
///
/// `index` is a successor position in [`HasSuccessors::successors`] order.
/// [`Self::successor_operands`] returns `None` when the statement forwards
/// no operand list to that successor; a present empty list is distinct from
/// a missing one. [`Self::edit_successor_operands`] is the only mutation
/// path, so any storage (a `Vec`, an inline slot, ...) can take part in CFG
/// rewrites.
///
/// `#[derive(Dialect)]` generates an implementation that forwards through
/// `#[wraps]` variants and forwards nothing otherwise. A dialect whose
/// operations forward operands marks itself `#[kirin(branch_op)]` and
/// implements this trait by hand.
pub trait BranchOp {
    fn successor_operands(&self, index: usize) -> Option<&[crate::SSAValue]>;

    /// Apply one edit to the operand list forwarded on successor `index`,
    /// preserving operand order. On error the definition must be unchanged.
    /// A `Vec` or `SmallVec` list can delegate to
    /// [`SuccessorOperandEdit::apply_to_vec`] or
    /// [`SuccessorOperandEdit::apply_to_smallvec`].
    /// The rewriter stages all edge edits on clones before committing any.
    fn edit_successor_operands(
        &mut self,
        index: usize,
        edit: SuccessorOperandEdit,
    ) -> Result<(), SuccessorOperandEditError>;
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
    + BranchOp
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
}

#[cfg(test)]
mod tests {
    use super::{SuccessorOperandEdit, SuccessorOperandEditError};
    use crate::{SSAValue, TestSSAValue};

    #[test]
    fn smallvec_edits_share_the_vec_bounds_checks() {
        let v = |n| SSAValue::from(TestSSAValue(n));
        let mut list: smallvec::SmallVec<[SSAValue; 2]> = smallvec::smallvec![v(0)];
        SuccessorOperandEdit::Insert { at: 1, value: v(1) }
            .apply_to_smallvec(&mut list)
            .unwrap();
        assert_eq!(list.as_slice(), [v(0), v(1)]);
        assert_eq!(
            SuccessorOperandEdit::Insert { at: 3, value: v(2) }.apply_to_smallvec(&mut list),
            Err(SuccessorOperandEditError::IndexOutOfRange)
        );
        assert_eq!(
            SuccessorOperandEdit::Remove { at: 2 }.apply_to_smallvec(&mut list),
            Err(SuccessorOperandEditError::IndexOutOfRange)
        );
        assert_eq!(list.as_slice(), [v(0), v(1)]);
        SuccessorOperandEdit::Remove { at: 0 }
            .apply_to_smallvec(&mut list)
            .unwrap();
        assert_eq!(list.as_slice(), [v(1)]);
    }
}
