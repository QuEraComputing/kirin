use std::fmt;

use kirin_array::{
    ArrayError, ArrayRef, ArrayRefType, ArrayType, DenseArray, HasArrayType,
    interpreter::{ArrayRefValue, ArrayValue},
};
use kirin_chumsky::chumsky::prelude::*;
use kirin_chumsky::{BoxedParser, DirectlyParsable, HasParser, TokenInput};
use kirin_ir::{Placeholder, TypeResolution, Typeof};
use kirin_prettyless::PrettyPrintViaDisplay;

use crate::SimpleType;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ArrayTestType {
    Scalar(SimpleType),
    Array(ArrayType<SimpleType>),
    ArrayRef(ArrayRefType<SimpleType>),
}

impl fmt::Display for ArrayTestType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scalar(ty) => ty.fmt(f),
            Self::Array(ty) => ty.fmt(f),
            Self::ArrayRef(ty) => ty.fmt(f),
        }
    }
}

impl PrettyPrintViaDisplay for ArrayTestType {}

impl Placeholder for ArrayTestType {
    fn placeholder() -> Self {
        Self::Scalar(SimpleType::Bottom)
    }
}

impl TypeResolution for ArrayTestType {
    fn is_resolved(&self) -> bool {
        match self {
            Self::Scalar(ty) => ty.is_resolved(),
            Self::Array(ty) => ty.element().is_resolved(),
            Self::ArrayRef(ty) => ty.contents().element().is_resolved(),
        }
    }
}

impl Typeof<ArrayTestType> for i64 {
    fn type_of(&self) -> ArrayTestType {
        ArrayTestType::Scalar(SimpleType::I64)
    }
}

impl DirectlyParsable for ArrayTestType {}

impl<'t> HasParser<'t> for ArrayTestType {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        choice((
            ArrayType::<SimpleType>::parser().map(Self::Array),
            ArrayRefType::<SimpleType>::parser().map(Self::ArrayRef),
            SimpleType::parser().map(Self::Scalar),
        ))
        .boxed()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ArrayTestValue {
    Integer(i64),
    Array(DenseArray<Self>),
    ArrayRef(ArrayRef<Self, SimpleType>),
}

impl From<i64> for ArrayTestValue {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl ArrayValue for ArrayTestValue {
    fn as_array(&self) -> Result<&DenseArray<Self>, ArrayError> {
        match self {
            Self::Array(array) => Ok(array),
            _ => Err(ArrayError::ExpectedArray),
        }
    }

    fn into_array(self) -> Result<DenseArray<Self>, ArrayError> {
        match self {
            Self::Array(array) => Ok(array),
            _ => Err(ArrayError::ExpectedArray),
        }
    }

    fn from_array(array: DenseArray<Self>) -> Self {
        Self::Array(array)
    }

    fn as_index(&self) -> Result<i64, ArrayError> {
        match self {
            Self::Integer(value) => Ok(*value),
            _ => Err(ArrayError::ExpectedIndex),
        }
    }

    fn from_index(index: i64) -> Self {
        Self::Integer(index)
    }
}

impl HasArrayType for ArrayTestType {
    type Element = SimpleType;

    fn as_array_type(&self) -> Option<&ArrayType<SimpleType>> {
        match self {
            Self::Array(ty) => Some(ty),
            _ => None,
        }
    }

    fn as_array_ref_type(&self) -> Option<&ArrayRefType<SimpleType>> {
        match self {
            Self::ArrayRef(ty) => Some(ty),
            _ => None,
        }
    }
}

impl ArrayRefValue<SimpleType> for ArrayTestValue {
    fn as_array_ref(&self) -> Result<&ArrayRef<Self, SimpleType>, ArrayError> {
        match self {
            Self::ArrayRef(reference) => Ok(reference),
            _ => Err(ArrayError::ExpectedArrayRef),
        }
    }

    fn from_array_ref(reference: ArrayRef<Self, SimpleType>) -> Self {
        Self::ArrayRef(reference)
    }

    fn matches_element_type(&self, ty: &SimpleType) -> bool {
        matches!(ty, SimpleType::Any) || matches!((self, ty), (Self::Integer(_), SimpleType::I64))
    }
}
