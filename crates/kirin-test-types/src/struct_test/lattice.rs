use kirin_ir::{HasBottom, HasTop, Lattice, Widen};
use kirin_struct::{RecordRepr, StructDomain, StructType, StructValue, StructView};

use super::StructTestType;
use crate::SimpleType;

/// A constant-propagation domain for the struct test language: flat integer
/// constants and records joined field by field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructConstValue {
    Bottom,
    Integer(i64),
    Record(StructValue<Self, SimpleType>),
    Top,
}

impl StructConstValue {
    /// Combines two records of one schema field by field, or gives `None`.
    fn zip_records(&self, other: &Self, combine: impl Fn(&Self, &Self) -> Self) -> Option<Self> {
        let (Self::Record(lhs), Self::Record(rhs)) = (self, other) else {
            return None;
        };
        if lhs.ty() != rhs.ty() {
            return None;
        }
        let fields = lhs
            .fields()
            .iter()
            .zip(rhs.fields())
            .map(|(lhs, rhs)| combine(lhs, rhs))
            .collect();
        StructValue::new(lhs.ty().clone(), fields, |_, _| true)
            .ok()
            .map(Self::Record)
    }
}

impl Lattice for StructConstValue {
    fn join(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Bottom, value) | (value, Self::Bottom) => value.clone(),
            (lhs, rhs) if lhs == rhs => lhs.clone(),
            _ => self.zip_records(other, Lattice::join).unwrap_or(Self::Top),
        }
    }

    fn meet(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Top, value) | (value, Self::Top) => value.clone(),
            (lhs, rhs) if lhs == rhs => lhs.clone(),
            _ => self
                .zip_records(other, Lattice::meet)
                .unwrap_or(Self::Bottom),
        }
    }

    fn is_subseteq(&self, other: &Self) -> bool {
        self.join(other) == *other
    }
}

impl HasBottom for StructConstValue {
    fn bottom() -> Self {
        Self::Bottom
    }
}

impl HasTop for StructConstValue {
    fn top() -> Self {
        Self::Top
    }
}

/// The domain has finite height for a fixed program, so joins terminate.
impl Widen for StructConstValue {
    fn widen(&self, other: &Self) -> Self {
        self.join(other)
    }
}

impl StructDomain<StructTestType> for StructConstValue {
    fn struct_type(ty: &StructTestType) -> Option<&StructType<Self::FieldType>> {
        ty.as_record()
    }
}

impl RecordRepr for StructConstValue {
    type FieldType = SimpleType;

    fn as_struct(&self) -> StructView<'_, Self, Self::FieldType> {
        match self {
            Self::Record(record) => StructView::Record(record),
            Self::Bottom | Self::Top => StructView::Summary(self.clone()),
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
        match self {
            Self::Integer(_) => *ty == SimpleType::I64,
            Self::Bottom | Self::Top => true,
            Self::Record(_) => false,
        }
    }
}
