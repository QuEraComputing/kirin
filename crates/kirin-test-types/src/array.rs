use std::fmt;

use kirin_array::{
    ArrayError, ArrayRef, ArrayRefType, ArrayType, DenseArray, HasArrayType,
    interpreter::{ArrayFactory, ArrayRefValue, ArrayStorage, ArrayTypedValue, ArrayValue},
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

impl Typeof<ArrayTestType> for DenseArray<i64> {
    fn type_of(&self) -> ArrayTestType {
        let shape: Vec<_> = self.shape().iter().copied().map(Some).collect();
        ArrayTestType::Array(ArrayType::new(SimpleType::I64, shape))
    }

    fn resolve_annotation(self, annotation: &ArrayTestType) -> Result<Self, Self> {
        let ArrayTestType::Array(array) = annotation else {
            return Err(self);
        };
        let compatible = array.element() == &SimpleType::I64
            && array.rank() == self.rank()
            && array
                .shape()
                .iter()
                .zip(self.shape())
                .all(|(expected, &actual)| expected.is_none_or(|extent| extent == actual));
        if compatible { Ok(self) } else { Err(self) }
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
    Array(ArrayStorage<'static, Self, SimpleType>),
    ArrayRef(ArrayRef<Self, SimpleType>),
}

impl From<i64> for ArrayTestValue {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl TryFrom<ArrayTestValue> for i64 {
    type Error = ArrayError;

    fn try_from(value: ArrayTestValue) -> Result<Self, Self::Error> {
        value.as_index()
    }
}

impl From<ArrayStorage<'static, Self, SimpleType>> for ArrayTestValue {
    fn from(array: ArrayStorage<'static, Self, SimpleType>) -> Self {
        Self::Array(array)
    }
}

impl<T> TryFrom<DenseArray<T>> for ArrayTestValue
where
    T: TryFrom<Self> + Clone + fmt::Debug + Send + Sync + 'static,
    DenseArray<T>: Typeof<ArrayTestType>,
    Self: From<T>,
{
    type Error = ArrayError;

    fn try_from(value: DenseArray<T>) -> Result<Self, Self::Error> {
        let ArrayTestType::Array(ty) = value.type_of() else {
            return Err(ArrayError::ExpectedArrayType);
        };
        Ok(ArrayStorage::typed(ty.element().clone(), value).into())
    }
}

impl ArrayValue for ArrayTestValue {
    fn into_array(self) -> Result<DenseArray<Self>, ArrayError> {
        match self {
            Self::Array(array) => array.into_values(),
            _ => Err(ArrayError::ExpectedArray),
        }
    }

    fn from_array(array: DenseArray<Self>) -> Self {
        ArrayStorage::values(array).into()
    }

    fn array_shape(&self) -> Result<&[usize], ArrayError> {
        match self {
            Self::Array(array) => Ok(array.shape()),
            _ => Err(ArrayError::ExpectedArray),
        }
    }

    fn array_get_flat(&self, index: usize) -> Result<Self, ArrayError> {
        match self {
            Self::Array(array) => array
                .get_flat(index)
                .ok_or(ArrayError::MissingBufferElement { index }),
            _ => Err(ArrayError::ExpectedArray),
        }
    }

    fn array_set_flat(self, index: usize, value: Self) -> Result<Self, ArrayError> {
        match self {
            Self::Array(array) => array.set_flat(index, value).map(Self::Array),
            _ => Err(ArrayError::ExpectedArray),
        }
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

impl ArrayTypedValue<SimpleType> for ArrayTestValue {
    fn matches_element_type(&self, ty: &SimpleType) -> bool {
        matches!(ty, SimpleType::Any) || matches!((self, ty), (Self::Integer(_), SimpleType::I64))
    }

    fn array_factory(element: &SimpleType) -> Option<ArrayFactory<Self, SimpleType>> {
        matches!(element, SimpleType::I64).then(ArrayStorage::typed_factory::<i64>)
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
}

/// An array value domain with no references: it implements only the value
/// traits, so it runs `array` value operations but not `array` reference ops.
#[derive(Debug, Clone, PartialEq)]
pub enum ArrayPureValue {
    Integer(i64),
    Array(DenseArray<Self>),
}

impl From<i64> for ArrayPureValue {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl ArrayValue for ArrayPureValue {
    fn into_array(self) -> Result<DenseArray<Self>, ArrayError> {
        match self {
            Self::Array(array) => Ok(array),
            _ => Err(ArrayError::ExpectedArray),
        }
    }

    fn from_array(array: DenseArray<Self>) -> Self {
        Self::Array(array)
    }

    fn array_shape(&self) -> Result<&[usize], ArrayError> {
        match self {
            Self::Array(array) => Ok(array.shape()),
            _ => Err(ArrayError::ExpectedArray),
        }
    }

    fn array_get_flat(&self, index: usize) -> Result<Self, ArrayError> {
        match self {
            Self::Array(array) => array
                .elements()
                .get(index)
                .cloned()
                .ok_or(ArrayError::MissingBufferElement { index }),
            _ => Err(ArrayError::ExpectedArray),
        }
    }

    fn array_set_flat(self, index: usize, value: Self) -> Result<Self, ArrayError> {
        match self {
            Self::Array(array) => array.set_flat(index, value).map(Self::Array),
            _ => Err(ArrayError::ExpectedArray),
        }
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

impl ArrayTypedValue<SimpleType> for ArrayPureValue {
    fn matches_element_type(&self, ty: &SimpleType) -> bool {
        matches!(ty, SimpleType::Any) || matches!((self, ty), (Self::Integer(_), SimpleType::I64))
    }
}
