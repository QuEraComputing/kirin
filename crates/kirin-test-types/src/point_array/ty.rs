use std::fmt;

use kirin_array::{
    ArrayRefType, ArrayType,
    interpreter::{ArrayElementType, ArrayFactory, ArrayStorage},
};
use kirin_chumsky::chumsky::prelude::*;
use kirin_chumsky::{BoxedParser, DirectlyParsable, HasParser, TokenInput};
use kirin_ir::Placeholder;
use kirin_prettyless::PrettyPrintViaDisplay;
use kirin_struct::{
    StructType,
    array::{StructBuffer, StructElementType},
};

use super::PointArrayValue;

use crate::SimpleType;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PointArrayElement {
    Scalar(SimpleType),
    Record(StructType<Self>),
}

impl fmt::Display for PointArrayElement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scalar(ty) => ty.fmt(f),
            Self::Record(ty) => ty.fmt(f),
        }
    }
}

impl<'t> HasParser<'t> for PointArrayElement {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        recursive(|element| {
            SimpleType::parser()
                .map(Self::Scalar)
                .or(StructType::parser_with(element.boxed()).map(Self::Record))
        })
        .boxed()
    }
}

impl ArrayElementType<PointArrayValue> for PointArrayElement {
    fn typed_factory(&self) -> Option<ArrayFactory<PointArrayValue, Self>> {
        match self {
            Self::Scalar(SimpleType::I64) => Some(ArrayStorage::typed_factory::<i64>()),
            Self::Record(_) => Some(StructBuffer::factory()),
            Self::Scalar(_) => None,
        }
    }
}

impl StructElementType for PointArrayElement {
    fn as_struct_type(&self) -> Option<&StructType<Self>> {
        match self {
            Self::Record(ty) => Some(ty),
            Self::Scalar(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PointArrayType {
    Element(PointArrayElement),
    Array(ArrayType<PointArrayElement>),
    Ref(ArrayRefType<PointArrayElement>),
}

impl fmt::Display for PointArrayType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Element(ty) => ty.fmt(f),
            Self::Array(ty) => ty.fmt(f),
            Self::Ref(ty) => ty.fmt(f),
        }
    }
}

impl Placeholder for PointArrayType {
    fn placeholder() -> Self {
        Self::Element(PointArrayElement::Scalar(SimpleType::Bottom))
    }
}

impl DirectlyParsable for PointArrayType {}
impl PrettyPrintViaDisplay for PointArrayType {}

impl<'t> HasParser<'t> for PointArrayType {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        choice((
            ArrayType::<PointArrayElement>::parser().map(Self::Array),
            ArrayRefType::<PointArrayElement>::parser().map(Self::Ref),
            PointArrayElement::parser().map(Self::Element),
        ))
        .boxed()
    }
}
