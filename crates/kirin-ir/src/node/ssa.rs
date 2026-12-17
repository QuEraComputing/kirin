use crate::arena::{GetInfo, GetInfoMut, Id, Identifier};
use crate::identifier;
use crate::{Dialect, Symbol};
use smallvec::SmallVec;

use super::digraph::DiGraph;
use super::port::{Port, PortParent};
use super::{block::Block, stmt::Statement};

identifier! {
    /// Represents a general SSA value that can be either
    /// a value produced by a statement or an argument to a block.

    /// If you are certain about the kind of SSA value, consider using
    /// `ResultValue` or `BlockArgument` instead.
    struct SSAValue
}

identifier! {
    /// Represents a value produced by a statement.
    struct ResultValue
}

identifier! {
    /// Represents an argument to a block.
    struct BlockArgument
}

identifier! {
    /// Represents a deleted SSA value. Used as a placeholder.
    ///
    /// This points to the original SSA value's ID.
    struct DeletedSSAValue
}

macro_rules! impl_ssa_display {
    ($name:ident) => {
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "%{}", self.0.raw())
            }
        }
    };
}

impl_ssa_display!(SSAValue);
impl_ssa_display!(ResultValue);
impl_ssa_display!(BlockArgument);
impl_ssa_display!(DeletedSSAValue);
// Port has its own Display impl in port.rs

/// Represents a test SSA value. Used in tests only.
/// This SSAValue may not exist in the SSA database.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct TestSSAValue(pub usize);

/// Information about an SSA value in finalized IR.
///
/// After [`BuilderStageInfo::finalize`](crate::BuilderStageInfo::finalize),
/// every SSA value is guaranteed to have a type and a resolved kind.
///
/// Reverse uses are not part of the record's public surface: read them with
/// [`StageInfo::uses`](crate::StageInfo::uses). Equality, debug output and
/// serialization of a standalone record cover only the fields above, so they
/// are the same with or without the `dense-uses` feature. Serializing the
/// containing stage keeps the use lists.
#[derive(Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(bound(
        serialize = "L::Type: serde::Serialize",
        deserialize = "L::Type: serde::Deserialize<'de>"
    ))
)]
pub struct SSAInfo<L: Dialect> {
    pub(crate) id: SSAValue,
    pub(crate) name: Option<Symbol>,
    pub(crate) ty: L::Type,
    pub(crate) kind: SSAKind,
    #[cfg(not(feature = "dense-uses"))]
    #[cfg_attr(feature = "serde", serde(skip))]
    pub(crate) uses: SmallVec<[Use; 2]>,
}

impl<L: Dialect> PartialEq for SSAInfo<L> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.name == other.name
            && self.ty == other.ty
            && self.kind == other.kind
    }
}

impl<L: Dialect> Eq for SSAInfo<L> {}

impl<L: Dialect> std::fmt::Debug for SSAInfo<L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SSAInfo")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("ty", &self.ty)
            .field("kind", &self.kind)
            .finish()
    }
}

impl<L: Dialect> Default for SSAInfo<L>
where
    L::Type: Default,
{
    fn default() -> Self {
        Self {
            id: SSAValue(Id::from_raw(0)),
            name: None,
            ty: L::Type::default(),
            kind: SSAKind::Result(Statement(Id::from_raw(0)), 0),
            #[cfg(not(feature = "dense-uses"))]
            uses: SmallVec::new(),
        }
    }
}

impl<L: Dialect> SSAInfo<L> {
    pub fn new(id: SSAValue, name: Option<Symbol>, ty: L::Type, kind: SSAKind) -> Self {
        Self {
            id,
            name,
            ty,
            kind,
            #[cfg(not(feature = "dense-uses"))]
            uses: SmallVec::new(),
        }
    }

    pub fn id(&self) -> SSAValue {
        self.id
    }

    pub fn name(&self) -> Option<Symbol> {
        self.name
    }

    pub fn ty(&self) -> &L::Type {
        &self.ty
    }

    pub fn set_ty(&mut self, ty: L::Type) {
        self.ty = ty;
    }

    /// Returns the [`SSAKind`] for this SSA value.
    pub fn kind(&self) -> &SSAKind {
        &self.kind
    }
}

/// Build-time SSA info — type may be absent, kind may be unresolved.
/// Used during IR construction by parsers and builders.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(bound(
        serialize = "L::Type: serde::Serialize",
        deserialize = "L::Type: serde::Deserialize<'de>"
    ))
)]
pub struct BuilderSSAInfo<L: Dialect> {
    pub(crate) id: SSAValue,
    pub(crate) name: Option<Symbol>,
    pub(crate) ty: Option<L::Type>,
    pub(crate) kind: BuilderSSAKind,
    pub(crate) uses: SmallVec<[Use; 2]>,
}

impl<L: Dialect> BuilderSSAInfo<L> {
    pub fn new(
        id: SSAValue,
        name: Option<Symbol>,
        ty: Option<L::Type>,
        kind: BuilderSSAKind,
    ) -> Self {
        Self {
            id,
            name,
            ty,
            kind,
            uses: SmallVec::new(),
        }
    }

    pub fn id(&self) -> SSAValue {
        self.id
    }

    pub fn name(&self) -> Option<Symbol> {
        self.name
    }

    pub fn ty(&self) -> Option<&L::Type> {
        self.ty.as_ref()
    }

    pub fn set_ty(&mut self, ty: L::Type) {
        self.ty = Some(ty);
    }

    /// Returns the clean [`SSAKind`] for this SSA value.
    ///
    /// # Panics
    ///
    /// Panics if the SSA kind is `Unresolved` or `Test`. This should only be
    /// called on finalized IR (after [`BuilderStageInfo::finalize`](crate::BuilderStageInfo::finalize)).
    pub fn kind(&self) -> SSAKind {
        self.kind.as_resolved().unwrap_or_else(|| {
            panic!(
                "BuilderSSAInfo::kind() called on unresolved SSA value {:?} (kind: {:?}). \
                 Use builder_kind() for build-time access.",
                self.id, self.kind
            )
        })
    }

    /// Returns the build-time [`BuilderSSAKind`] for this SSA value.
    ///
    /// Use this in builder code that may encounter `Unresolved` or `Test` variants.
    /// Downstream consumers should use [`kind()`](Self::kind) instead.
    pub fn builder_kind(&self) -> &BuilderSSAKind {
        &self.kind
    }

    /// Sets the build-time [`BuilderSSAKind`] for this SSA value.
    ///
    /// Used by the emit layer to update forward-reference placeholders
    /// with the correct result index.
    pub fn set_builder_kind(&mut self, kind: BuilderSSAKind) {
        self.kind = kind;
    }

    /// Reverse uses are not maintained during construction, so this list is
    /// empty; finalization derives the stage's index from the IR. Read uses
    /// from the finalized stage with [`StageInfo::uses`](crate::StageInfo::uses).
    pub fn uses(&self) -> &SmallVec<[Use; 2]> {
        &self.uses
    }

    /// Check that the value may enter a finalized stage: its kind is
    /// resolved and not a test placeholder, and it has a type.
    pub fn check(&self) -> Result<(), crate::FinalizeError> {
        self.resolved_kind().map(drop)
    }

    /// The resolved kind, if the value passes [`check`](Self::check).
    fn resolved_kind(&self) -> Result<SSAKind, crate::FinalizeError> {
        let kind = self.kind.as_resolved().ok_or(match self.kind {
            BuilderSSAKind::Test => crate::FinalizeError::TestSSA(self.id),
            _ => crate::FinalizeError::UnresolvedSSA(self.id),
        })?;
        match self.ty {
            Some(_) => Ok(kind),
            None => Err(crate::FinalizeError::MissingType(self.id)),
        }
    }

    /// Convert to finalized SSAInfo. Fails as [`check`](Self::check) does.
    pub fn finalize(self) -> Result<SSAInfo<L>, crate::FinalizeError> {
        let kind = self.resolved_kind()?;
        let ty = self.ty.ok_or(crate::FinalizeError::MissingType(self.id))?;
        Ok(SSAInfo {
            id: self.id,
            name: self.name,
            ty,
            kind,
            #[cfg(not(feature = "dense-uses"))]
            uses: self.uses,
        })
    }
}

impl<L: Dialect> From<SSAInfo<L>> for BuilderSSAInfo<L> {
    fn from(info: SSAInfo<L>) -> Self {
        Self {
            id: info.id,
            name: info.name,
            ty: Some(info.ty),
            kind: BuilderSSAKind::from(info.kind),
            // The builder does not maintain reverse uses; finalization
            // derives them again.
            uses: SmallVec::new(),
        }
    }
}

/// One def-use edge: a position in the IR that reads an SSA value.
///
/// Stored in [`StageInfo::uses`](crate::StageInfo) as the reverse index of the authoritative
/// storage. Two kinds of position read a value:
///
/// - a **statement operand** slot (the usual case — `arith.add`'s operands,
///   CFG branch arguments, `scf.yield` values, function returns), and
/// - a **`DiGraph` body yield** — a value the graph exports across its body
///   boundary. A yield has no backing statement (it lives in
///   [`DiGraphInfo::yields`](crate::DiGraphInfo)), so it cannot be named as a
///   statement operand, but it is a genuine use.
///
/// `UnGraph` has no analogue: its `Extra` is a list of edge *statements*, whose
/// operands are already ordinary statement-operand uses.
///
/// Derived and installed at finalization, then maintained incrementally by
/// [`Rewriter`](crate::Rewriter) on every operand and yield change.
/// [`verify_derived`](crate::verify_derived) checks the installed index
/// against a fresh derivation; it is never repaired in place.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Use {
    /// The `index`-th operand slot of `stmt`, in `HasArguments` order.
    StatementOperand { stmt: Statement, index: usize },
    /// The `index`-th yield slot of the directed graph body `graph`.
    DiGraphYield { graph: DiGraph, index: usize },
}

/// A lookup key for builder placeholders — resolved at build time to the real SSA value.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BuilderKey {
    /// Lookup by positional index.
    Index(usize),
    /// Lookup by name (interned symbol, matched against the builder's name declarations).
    Named(Symbol),
}

/// Build-time resolution info for [`BuilderSSAKind::Unresolved`] placeholders.
///
/// Each variant describes what the SSA value will eventually resolve to
/// once the enclosing builder (block, digraph, ungraph, statement) finalizes.
/// Must not appear in finalized IR.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ResolutionInfo {
    /// References a graph edge port by index or name.
    Port(BuilderKey),
    /// References a graph capture port by index or name.
    Capture(BuilderKey),
    /// References a block argument by index or name.
    BlockArgument(BuilderKey),
    /// A result SSA whose parent statement is not yet known.
    /// The `usize` is the result index in the statement's result list.
    Result(usize),
}

/// The kind of an SSA value in finalized IR.
///
/// After [`BuilderStageInfo::finalize`](crate::BuilderStageInfo::finalize),
/// every SSA value is guaranteed to have one of these three kinds.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SSAKind {
    Result(Statement, usize),
    BlockArgument(Block, usize),
    Port(PortParent, usize),
}

/// Build-time SSA kind that includes unresolved placeholders.
///
/// Used internally during IR construction. Must be resolved to an [`SSAKind`]
/// variant before finalization. Use [`BuilderSSAKind::as_resolved`] to convert.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BuilderSSAKind {
    Result(Statement, usize),
    BlockArgument(Block, usize),
    Port(PortParent, usize),
    /// Build-time placeholder — resolved by the appropriate builder/emitter.
    /// Must not appear in finalized IR.
    Unresolved(ResolutionInfo),
    /// A placeholder for tests to create SSA values that do not exist in the SSA database.
    Test,
}

impl BuilderSSAKind {
    /// Convert to a clean [`SSAKind`] if this is a resolved variant.
    ///
    /// Returns `None` for `Unresolved` and `Test` variants.
    pub fn as_resolved(&self) -> Option<SSAKind> {
        match *self {
            BuilderSSAKind::Result(stmt, idx) => Some(SSAKind::Result(stmt, idx)),
            BuilderSSAKind::BlockArgument(block, idx) => Some(SSAKind::BlockArgument(block, idx)),
            BuilderSSAKind::Port(parent, idx) => Some(SSAKind::Port(parent, idx)),
            BuilderSSAKind::Unresolved(_) | BuilderSSAKind::Test => None,
        }
    }
}

impl From<SSAKind> for BuilderSSAKind {
    fn from(kind: SSAKind) -> Self {
        match kind {
            SSAKind::Result(stmt, idx) => BuilderSSAKind::Result(stmt, idx),
            SSAKind::BlockArgument(block, idx) => BuilderSSAKind::BlockArgument(block, idx),
            SSAKind::Port(parent, idx) => BuilderSSAKind::Port(parent, idx),
        }
    }
}

impl From<TestSSAValue> for Id {
    fn from(value: TestSSAValue) -> Self {
        Id::from_raw(value.0)
    }
}

macro_rules! impl_from_ssa {
    ($name:ident) => {
        impl From<SSAValue> for $name {
            fn from(ssa: SSAValue) -> Self {
                $name(ssa.into())
            }
        }

        impl From<$name> for SSAValue {
            fn from(value: $name) -> Self {
                SSAValue(value.into())
            }
        }
    };
}

impl_from_ssa!(ResultValue);
impl_from_ssa!(BlockArgument);
impl_from_ssa!(DeletedSSAValue);
impl_from_ssa!(Port);

impl From<SSAValue> for TestSSAValue {
    fn from(ssa: SSAValue) -> Self {
        TestSSAValue(ssa.0.raw())
    }
}

impl From<TestSSAValue> for SSAValue {
    fn from(value: TestSSAValue) -> Self {
        SSAValue(value.into())
    }
}

impl From<&SSAValue> for SSAValue {
    fn from(ssa: &SSAValue) -> Self {
        SSAValue(ssa.0)
    }
}

macro_rules! impl_from_test {
    ($name:ident) => {
        impl From<TestSSAValue> for $name {
            fn from(tsv: TestSSAValue) -> Self {
                $name(tsv.into())
            }
        }
    };
}

impl_from_test!(ResultValue);
impl_from_test!(BlockArgument);
impl_from_test!(DeletedSSAValue);
impl_from_test!(Port);

/// GetInfo impl for SSAValue — returns `SSAInfo<L>` from finalized
/// `StageInfo` (clean types with `L::Type` and `SSAKind`).
///
/// Returns `None` when the arena lookup misses (a deleted ID, or one this
/// stage never allocated), or when a live slot holds `None`. A
/// [`StageInfo::with_builder`](crate::StageInfo::with_builder) session never
/// leaves one: a session that created a value failing its end-of-session
/// check (unresolved, a test placeholder, or untyped) reports it as a
/// [`FinalizeError`](crate::FinalizeError) and is undone.
impl<L: Dialect, T> GetInfo<L> for T
where
    T: Into<SSAValue> + Identifier,
{
    type Info = SSAInfo<L>;

    fn get_info<'a>(&self, stage: &'a crate::StageInfo<L>) -> Option<&'a Self::Info> {
        let item = stage.ssa_arena().get(*self)?;
        // Deref through Item to Option<SSAInfo<L>>, then unwrap the Option ref
        (**item).as_ref()
    }
}

impl<L: Dialect, T> GetInfoMut<L> for T
where
    T: Into<SSAValue> + Identifier,
{
    fn get_info_mut<'a>(&self, stage: &'a mut crate::StageInfo<L>) -> Option<&'a mut Self::Info> {
        stage.ssa_info_mut((*self).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ssa_value_conversion() {
        let rv = ResultValue(Id::from_raw(42));
        let ba = BlockArgument(Id::from_raw(84));

        let ssa_from_rv: SSAValue = rv.into();
        let ssa_from_ba: SSAValue = ba.into();

        assert_eq!(ssa_from_rv, SSAValue(Id::from_raw(42)));
        assert_eq!(ssa_from_ba, SSAValue(Id::from_raw(84)));
    }

    #[test]
    fn test_ssa_value_display() {
        assert_eq!(format!("{}", SSAValue(Id::from_raw(0))), "%0");
        assert_eq!(format!("{}", SSAValue(Id::from_raw(42))), "%42");
    }

    #[test]
    fn test_result_value_display() {
        assert_eq!(format!("{}", ResultValue(Id::from_raw(3))), "%3");
    }

    #[test]
    fn test_block_argument_display() {
        assert_eq!(format!("{}", BlockArgument(Id::from_raw(7))), "%7");
    }

    #[test]
    fn test_ssa_roundtrip_through_result_value() {
        let rv = ResultValue(Id::from_raw(42));
        let ssa: SSAValue = rv.into();
        let rv_back: ResultValue = ssa.into();
        assert_eq!(rv, rv_back);
    }

    #[test]
    fn test_ssa_roundtrip_through_block_argument() {
        let ba = BlockArgument(Id::from_raw(10));
        let ssa: SSAValue = ba.into();
        let ba_back: BlockArgument = ssa.into();
        assert_eq!(ba, ba_back);
    }

    #[test]
    fn test_test_ssa_value_conversion() {
        let tsv = TestSSAValue(5);
        let ssa: SSAValue = tsv.into();
        let tsv_back: TestSSAValue = ssa.into();
        assert_eq!(tsv, tsv_back);
    }

    #[test]
    fn test_ssa_from_ref() {
        let ssa = SSAValue(Id::from_raw(99));
        let ssa_copy: SSAValue = (&ssa).into();
        assert_eq!(ssa, ssa_copy);
    }
}
