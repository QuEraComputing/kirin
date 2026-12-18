use kirin::prelude::{CompileTimeValue, HasBottom, PrettyPrint};
use kirin_interpreter::dialect::{
    ClassicLiveness, ClassicLivenessInterp, DemandInterp, ForwardEval, Interpretable,
    SparseForwardEffect, SparseForwardInterp, StrongDemand,
};

use crate::{Struct, StructError, StructType, StructValue};

/// Embeds immutable records in a language's runtime value domain.
///
/// One implementation serves concrete execution and abstract interpretation:
/// an abstract domain answers [`StructView::Summary`] for values, such as ⊥
/// or ⊤, that stand for records without listing their fields.
pub trait RecordRepr: Sized {
    type FieldType: CompileTimeValue;

    fn as_struct(&self) -> StructView<'_, Self, Self::FieldType>;
    /// Take the record out of a value, or return the value unchanged.
    fn into_struct(self) -> Result<StructValue<Self, Self::FieldType>, Self>;
    fn from_struct(value: StructValue<Self, Self::FieldType>) -> Self;
    fn matches_field_type(&self, ty: &Self::FieldType) -> bool;
}

/// Connects a language's IR types to the record schemas of its values.
pub trait StructDomain<T>: RecordRepr {
    fn struct_type(ty: &T) -> Option<&StructType<Self::FieldType>>;
}

/// How a value of the domain presents itself to `struct.get`.
pub enum StructView<'a, V, E> {
    /// A record whose fields are known individually.
    Record(&'a StructValue<V, E>),
    /// A value that stands for records without listing their fields; every
    /// field reads as the carried value (for example ⊥ for ⊥ and ⊤ for ⊤).
    Summary(V),
    /// Not a record.
    NotStruct,
}

impl<I, T> Interpretable<I, ForwardEval> for Struct<T>
where
    I: SparseForwardInterp,
    I::Value: StructDomain<T>,
    I::Error: From<StructError>,
    T: CompileTimeValue + PrettyPrint,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        match self {
            Self::New { fields, ty, result } => {
                let ty = I::Value::struct_type(ty).ok_or(StructError::ExpectedStructType)?;
                let fields = interp.read_many(fields)?.into_iter().collect();
                let matches = <I::Value as RecordRepr>::matches_field_type;
                let record = StructValue::new(ty.clone(), fields, matches)?;
                interp.write(*result, I::Value::from_struct(record))?;
            }
            Self::Get {
                source,
                field,
                result,
            } => {
                let value = match interp.read(*source)?.as_struct() {
                    StructView::Record(record) => record
                        .get(field)
                        .cloned()
                        .ok_or_else(|| StructError::UnknownField(field.clone()))?,
                    StructView::Summary(value) => value,
                    StructView::NotStruct => return Err(StructError::ExpectedStructValue.into()),
                };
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
