use std::fmt::{self, Display};

use kirin_chumsky::chumsky::prelude::*;
use kirin_chumsky::{BoxedParser, DirectlyParsable, HasParser, TokenInput};
use kirin_ir::Placeholder;
use kirin_prettyless::PrettyPrintViaDisplay;
use kirin_struct::{
    StructType, StructValue,
    interpreter::{RecordRepr, RecordValue},
};

use crate::SimpleType;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum StructTestType {
    Scalar(SimpleType),
    Record(StructType<SimpleType>),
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructTestValue {
    Integer(i64),
    Record(StructValue<Self, SimpleType>),
}

impl RecordValue<StructTestType> for StructTestValue {
    fn struct_type(ty: &StructTestType) -> Option<&StructType<Self::FieldType>> {
        match ty {
            StructTestType::Record(ty) => Some(ty),
            StructTestType::Scalar(_) => None,
        }
    }
}

impl RecordRepr for StructTestValue {
    type FieldType = SimpleType;

    fn as_struct(&self) -> Option<&StructValue<Self, Self::FieldType>> {
        match self {
            Self::Record(record) => Some(record),
            Self::Integer(_) => None,
        }
    }

    fn into_struct(self) -> Result<StructValue<Self, Self::FieldType>, Self> {
        match self {
            Self::Record(record) => Ok(record),
            other => Err(other),
        }
    }

    fn from_struct(value: StructValue<Self, Self::FieldType>) -> Self {
        Self::Record(value)
    }

    fn matches_field_type(&self, ty: &Self::FieldType) -> bool {
        matches!((self, ty), (Self::Integer(_), SimpleType::I64))
    }
}
