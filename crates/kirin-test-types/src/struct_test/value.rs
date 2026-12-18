use kirin_struct::{RecordRepr, StructDomain, StructType, StructValue, StructView};

use super::StructTestType;
use crate::SimpleType;

/// Concrete runtime values of the struct test language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructTestValue {
    Integer(i64),
    Record(StructValue<Self, SimpleType>),
}

impl StructDomain<StructTestType> for StructTestValue {
    fn struct_type(ty: &StructTestType) -> Option<&StructType<Self::FieldType>> {
        ty.as_record()
    }
}

impl RecordRepr for StructTestValue {
    type FieldType = SimpleType;

    fn as_struct(&self) -> StructView<'_, Self, Self::FieldType> {
        match self {
            Self::Record(record) => StructView::Record(record),
            Self::Integer(_) => StructView::NotStruct,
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
