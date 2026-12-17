use std::borrow::Cow;

use kirin_array::{
    ArrayError, ArrayRef, DenseArray,
    interpreter::{ArrayFactory, ArrayRefValue, ArrayStorage, ArrayValue},
};
use kirin_struct::{
    RecordRepr, StructDomain, StructType, StructValue, StructView, array::StructBuffer,
};

use super::{PointArrayElement, PointArrayType};
use crate::SimpleType;

#[derive(Debug, Clone, PartialEq)]
pub enum PointArrayValue {
    Integer(i64),
    /// A field type without a typed array factory.
    Bool(bool),
    Record(StructValue<Self, PointArrayElement>),
    Array(ArrayStorage<'static, Self, PointArrayElement>),
    Ref(ArrayRef<Self, PointArrayElement>),
}

impl From<i64> for PointArrayValue {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl TryFrom<PointArrayValue> for i64 {
    type Error = ArrayError;

    fn try_from(value: PointArrayValue) -> Result<Self, Self::Error> {
        value.as_index()
    }
}

impl From<ArrayStorage<'static, Self, PointArrayElement>> for PointArrayValue {
    fn from(array: ArrayStorage<'static, Self, PointArrayElement>) -> Self {
        Self::Array(array)
    }
}

impl ArrayValue for PointArrayValue {
    fn as_array(&self) -> Result<Cow<'_, DenseArray<Self>>, ArrayError> {
        match self {
            Self::Array(array) => array.as_values(),
            _ => Err(ArrayError::ExpectedArray),
        }
    }

    fn into_array(self) -> Result<DenseArray<Self>, ArrayError> {
        match self {
            Self::Array(array) => array.into_values(),
            _ => Err(ArrayError::ExpectedArray),
        }
    }

    fn from_array(array: DenseArray<Self>) -> Self {
        Self::Array(ArrayStorage::values(array))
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
            Self::Integer(index) => Ok(*index),
            _ => Err(ArrayError::ExpectedIndex),
        }
    }

    fn from_index(index: i64) -> Self {
        Self::Integer(index)
    }
}

impl ArrayRefValue<PointArrayElement> for PointArrayValue {
    fn as_array_ref(&self) -> Result<&ArrayRef<Self, PointArrayElement>, ArrayError> {
        match self {
            Self::Ref(reference) => Ok(reference),
            _ => Err(ArrayError::ExpectedArrayRef),
        }
    }

    fn from_array_ref(reference: ArrayRef<Self, PointArrayElement>) -> Self {
        Self::Ref(reference)
    }

    fn matches_element_type(&self, ty: &PointArrayElement) -> bool {
        self.matches_field_type(ty)
    }

    fn array_factory(element: &PointArrayElement) -> Option<ArrayFactory<Self, PointArrayElement>> {
        match element {
            PointArrayElement::Scalar(SimpleType::I64) => {
                Some(ArrayStorage::typed_factory::<i64>())
            }
            PointArrayElement::Record(_) => Some(StructBuffer::factory()),
            PointArrayElement::Scalar(_) => None,
        }
    }
}

impl StructDomain<PointArrayType> for PointArrayValue {
    fn struct_type(ty: &PointArrayType) -> Option<&StructType<PointArrayElement>> {
        match ty {
            PointArrayType::Element(PointArrayElement::Record(ty)) => Some(ty),
            _ => None,
        }
    }
}

impl RecordRepr for PointArrayValue {
    type FieldType = PointArrayElement;

    fn as_struct(&self) -> StructView<'_, Self, PointArrayElement> {
        match self {
            Self::Record(value) => StructView::Record(value),
            _ => StructView::NotStruct,
        }
    }

    fn into_struct(self) -> Result<StructValue<Self, PointArrayElement>, Self> {
        match self {
            Self::Record(value) => Ok(value),
            other => Err(other),
        }
    }

    fn from_struct(value: StructValue<Self, PointArrayElement>) -> Self {
        Self::Record(value)
    }

    fn matches_field_type(&self, ty: &PointArrayElement) -> bool {
        match (self, ty) {
            (Self::Integer(_), PointArrayElement::Scalar(SimpleType::I64)) => true,
            (Self::Bool(_), PointArrayElement::Scalar(SimpleType::Bool)) => true,
            (Self::Record(value), PointArrayElement::Record(ty)) => value.ty() == ty,
            _ => false,
        }
    }
}
