use kirin_array::{Array, ArrayRefOps, DenseArray};
use kirin_constant::Constant;
use kirin_function::Lexical;
use kirin_interpreter::Interpretable;
use kirin_ir::Dialect;
use kirin_test_types::ArrayTestType;

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    Dialect,
    kirin_chumsky::HasParser,
    kirin_derive_chumsky::PrettyPrint,
    Interpretable,
)]
#[kirin(builders, type = ArrayTestType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
pub enum ArrayLanguage {
    #[wraps]
    Function(Lexical<ArrayTestType>),
    #[wraps]
    Constant(Constant<i64, ArrayTestType>),
    #[wraps]
    ArrayConstant(Constant<DenseArray<i64>, ArrayTestType>),
    #[wraps]
    #[chumsky(format = "array")]
    Array(Array<ArrayTestType>),
    #[wraps]
    #[chumsky(format = "array")]
    ArrayRef(ArrayRefOps<ArrayTestType>),
}

/// Array value operations without references, for value domains that do not
/// embed `ArrayRef`.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    Dialect,
    kirin_chumsky::HasParser,
    kirin_derive_chumsky::PrettyPrint,
    Interpretable,
)]
#[kirin(builders, type = ArrayTestType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
pub enum ArrayValueLanguage {
    #[wraps]
    Function(Lexical<ArrayTestType>),
    #[wraps]
    Constant(Constant<i64, ArrayTestType>),
    #[wraps]
    #[chumsky(format = "array")]
    Array(Array<ArrayTestType>),
}

/// Array operations without references or scalar literals, for constant propagation.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    Dialect,
    kirin_chumsky::HasParser,
    kirin_derive_chumsky::PrettyPrint,
    Interpretable,
)]
#[kirin(builders, type = ArrayTestType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
pub enum ConstPropArrayLanguage {
    #[wraps]
    Function(Lexical<ArrayTestType>),
    #[wraps]
    #[chumsky(format = "array")]
    Array(Array<ArrayTestType>),
}
