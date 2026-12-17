use std::fmt::{self, Display};

use kirin_chumsky::chumsky::prelude::*;
use kirin_chumsky::{BoxedParser, DirectlyParsable, HasParser, TokenInput};
use kirin_ir::Placeholder;
use kirin_prettyless::PrettyPrintViaDisplay;
use kirin_struct::StructType;

use crate::SimpleType;

/// IR types of the struct test language: scalars and inline record schemas.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum StructTestType {
    Scalar(SimpleType),
    Record(StructType<SimpleType>),
}

impl StructTestType {
    /// The record schema, if this is a record type.
    pub fn as_record(&self) -> Option<&StructType<SimpleType>> {
        match self {
            Self::Record(ty) => Some(ty),
            Self::Scalar(_) => None,
        }
    }
}

impl Display for StructTestType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scalar(ty) => ty.fmt(f),
            Self::Record(ty) => ty.fmt(f),
        }
    }
}

impl Placeholder for StructTestType {
    fn placeholder() -> Self {
        Self::Scalar(SimpleType::placeholder())
    }
}

impl DirectlyParsable for StructTestType {}
impl PrettyPrintViaDisplay for StructTestType {}

impl<'t> HasParser<'t> for StructTestType {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        choice((
            SimpleType::parser().map(Self::Scalar),
            StructType::<SimpleType>::parser().map(Self::Record),
        ))
        .boxed()
    }
}
