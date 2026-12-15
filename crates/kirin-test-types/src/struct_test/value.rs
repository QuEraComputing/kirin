use kirin_struct::{StructDomain, StructType, StructValue, StructView};

use super::StructTestType;
use crate::SimpleType;

/// Concrete runtime values of the struct test language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructTestValue {
    Integer(i64),
    Record(StructValue<Self, SimpleType>),
}

impl StructDomain<StructTestType> for StructTestValue {
    type FieldType = SimpleType;

    fn struct_type(ty: &StructTestType) -> Option<&StructType<Self::FieldType>> {
        ty.as_record()
    }

    fn as_struct(&self) -> StructView<'_, Self, Self::FieldType> {
        match self {
            Self::Record(record) => StructView::Record(record),
            Self::Integer(_) => StructView::NotStruct,
        }
    }

    fn from_struct(value: StructValue<Self, Self::FieldType>) -> Self {
        Self::Record(value)
    }

    fn matches_field_type(&self, ty: &Self::FieldType) -> bool {
        matches!((self, ty), (Self::Integer(_), SimpleType::I64))
    }
}
