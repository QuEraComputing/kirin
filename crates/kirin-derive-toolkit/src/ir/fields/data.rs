use crate::ir::{DefaultValue, Layout};

/// Classification of a field's semantic role in an IR statement.
///
/// Determined automatically from the field's Rust type during parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldCategory {
    /// SSA input value (`SSAValue` / `SSAValue<T>`).
    Argument,
    /// SSA output value (`ResultValue` / `ResultValue<T>`).
    Result,
    /// Basic block reference (`Block`).
    Block,
    /// Control-flow successor (`Successor`).
    Successor,
    /// Nested CFG (`CFG` / `CFG<T>`).
    CFG,
    /// Directed graph body (`DiGraph`).
    DiGraph,
    /// Undirected graph body (`UnGraph`).
    UnGraph,
    /// Function signature (`Signature` / `Signature<T>`).
    Signature,
    /// Symbol reference (`Symbol`).
    Symbol,
    /// Plain Rust value (anything not recognized as an IR primitive).
    Value,
}

impl FieldCategory {
    /// Returns true for categories that represent SSA values (Argument, Result).
    pub fn is_ssa_like(&self) -> bool {
        matches!(self, FieldCategory::Argument | FieldCategory::Result)
    }
}

/// Semantic data associated with a field, varying by [`FieldCategory`].
///
/// `Argument` and `Result` variants carry an `ssa_type` expression from `#[kirin(type = ...)]`.
/// `Value` carries the original Rust type and optional default/into metadata.
#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub enum FieldData<L: Layout> {
    /// The SSA input value. The `ssa_type` is `None` when the field does not have
    /// `#[kirin(type = ...)]`. This results in not verifying the input type. Does not
    /// default to `T::Placeholder`.
    Argument {
        storage: Option<Box<super::SsaStorage>>,
        ssa_type: Option<syn::Expr>,
    },
    /// SSA output value. When the user omits `#[kirin(type = ...)]`, `ssa_type`
    /// defaults to `ir_type::placeholder()` (from the enum/struct-level
    /// `#[kirin(type = T)]`) and `is_auto_placeholder` is set to `true`.
    /// Codegen uses this flag to conditionally add `T: Placeholder` bounds.
    Result {
        storage: Option<Box<super::SsaStorage>>,
        ssa_type: syn::Expr,
        is_auto_placeholder: bool,
    },
    Block,
    Successor,
    CFG,
    DiGraph,
    UnGraph,
    Signature,
    Symbol,
    Value {
        ty: syn::Type,
        default: Option<DefaultValue>,
        into: bool,
        extra: L::ExtraFieldAttrs,
    },
}

impl<L: Layout> Clone for FieldData<L> {
    fn clone(&self) -> Self {
        match self {
            FieldData::Argument { ssa_type, storage } => FieldData::Argument {
                storage: storage.clone(),
                ssa_type: ssa_type.clone(),
            },
            FieldData::Result {
                storage,
                ssa_type,
                is_auto_placeholder,
            } => FieldData::Result {
                storage: storage.clone(),
                ssa_type: ssa_type.clone(),
                is_auto_placeholder: *is_auto_placeholder,
            },
            FieldData::Block => FieldData::Block,
            FieldData::Successor => FieldData::Successor,
            FieldData::CFG => FieldData::CFG,
            FieldData::DiGraph => FieldData::DiGraph,
            FieldData::UnGraph => FieldData::UnGraph,
            FieldData::Signature => FieldData::Signature,
            FieldData::Symbol => FieldData::Symbol,
            FieldData::Value {
                ty,
                default,
                into,
                extra,
            } => FieldData::Value {
                ty: ty.clone(),
                default: default.clone(),
                into: *into,
                extra: extra.clone(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_category_is_ssa_like_argument() {
        assert!(FieldCategory::Argument.is_ssa_like());
    }

    #[test]
    fn field_category_is_ssa_like_result() {
        assert!(FieldCategory::Result.is_ssa_like());
    }

    #[test]
    fn field_category_is_ssa_like_block() {
        assert!(!FieldCategory::Block.is_ssa_like());
    }

    #[test]
    fn field_category_is_ssa_like_successor() {
        assert!(!FieldCategory::Successor.is_ssa_like());
    }

    #[test]
    fn field_category_is_ssa_like_cfg() {
        assert!(!FieldCategory::CFG.is_ssa_like());
    }

    #[test]
    fn field_category_is_ssa_like_signature() {
        assert!(!FieldCategory::Signature.is_ssa_like());
    }

    #[test]
    fn field_category_is_ssa_like_symbol() {
        assert!(!FieldCategory::Symbol.is_ssa_like());
    }

    #[test]
    fn field_category_is_ssa_like_value() {
        assert!(!FieldCategory::Value.is_ssa_like());
    }
}
