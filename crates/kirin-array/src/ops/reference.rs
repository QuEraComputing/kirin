use kirin::prelude::*;

/// Operations on mutable array references. Allocation creates a new identity,
/// and a replacement is visible to every alias, so these are not pure.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[non_exhaustive]
#[kirin(builders, type = T)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ArrayRefOps<T: CompileTimeValue + PrettyPrint> {
    /// Allocate a fresh reference with the given element and shape contract.
    #[chumsky(format = "$new_ref {initial} -> {ty}")]
    NewRef {
        initial: SSAValue,
        #[kirin(type = ty.clone())]
        result: ResultValue,
        ty: T,
    },
    /// Read the current array without changing the shared reference.
    #[chumsky(format = "$snapshot {reference} -> {ty}")]
    Snapshot {
        reference: SSAValue,
        #[kirin(type = ty.clone())]
        result: ResultValue,
        ty: T,
    },
    /// Replace the current array for every alias of the reference.
    #[chumsky(format = "$replace {reference}, {contents}")]
    Replace {
        reference: SSAValue,
        contents: SSAValue,
    },
}
