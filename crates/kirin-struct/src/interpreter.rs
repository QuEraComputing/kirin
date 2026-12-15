use kirin::prelude::{CompileTimeValue, HasBottom, PrettyPrint};
use kirin_interpreter::dialect::{
    ClassicLiveness, ClassicLivenessInterp, DemandInterp, ForwardEval, Interpretable,
    SparseForwardEffect, SparseForwardInterp, StrongDemand,
};

use crate::{Struct, StructError, StructType, StructValue};

/// Embeds immutable records in the language's runtime value domain.
pub trait RecordRepr: Sized {
    type FieldType: CompileTimeValue;

    fn as_struct(&self) -> Option<&StructValue<Self, Self::FieldType>>;
    /// Take the record out of a value, or return the value unchanged.
    fn into_struct(self) -> Result<StructValue<Self, Self::FieldType>, Self>;
    fn from_struct(value: StructValue<Self, Self::FieldType>) -> Self;
    fn matches_field_type(&self, ty: &Self::FieldType) -> bool;
}

/// Connects the language's IR types to the record schemas of its values.
pub trait RecordValue<T>: RecordRepr {
    fn struct_type(ty: &T) -> Option<&StructType<Self::FieldType>>;
}

impl<I, T> Interpretable<I, ForwardEval> for Struct<T>
where
    I: SparseForwardInterp,
    I::Value: RecordValue<T> + Clone,
    I::Error: From<StructError>,
    T: CompileTimeValue + PrettyPrint,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        match self {
            Self::New { fields, ty, result } => {
                let ty = I::Value::struct_type(ty).ok_or(StructError::ExpectedStructType)?;
                let fields = interp.read_many(fields)?.into_iter().collect();
                let record = StructValue::new(ty.clone(), fields, I::Value::matches_field_type)?;
                interp.write(*result, I::Value::from_struct(record))?;
            }
            Self::Get {
                source,
                field,
                result,
            } => {
                let source = interp.read(*source)?;
                let record = source.as_struct().ok_or(StructError::ExpectedStructValue)?;
                let value = record
                    .get(field)
                    .cloned()
                    .ok_or_else(|| StructError::UnknownField(field.clone()))?;
                interp.write(*result, value)?;
            }
        }
        Ok(SparseForwardEffect::Next)
    }
}

impl<I, T> Interpretable<I, StrongDemand> for Struct<T>
where
    I: DemandInterp,
    I::Value: HasBottom + PartialEq,
    T: CompileTimeValue + PrettyPrint,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.demand_uses_if_observable(self)
    }
}

impl<I, T> Interpretable<I, ClassicLiveness> for Struct<T>
where
    I: ClassicLivenessInterp,
    T: CompileTimeValue + PrettyPrint,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.gen_uses_kill_defs(self)
    }
}
