use kirin::prelude::{CompileTimeValue, PrettyPrint, SSAValue};
use kirin_interpreter::dialect::{
    ForwardEval, Interpretable, SparseForwardEffect, SparseForwardInterp,
};

use super::{ArrayRefValue, ArrayValue};
use crate::{Array, ArrayError, ArrayRef, HasArrayType};

/// Concrete execution only; see the [module docs](super).
impl<I, T> Interpretable<I, ForwardEval> for Array<T>
where
    I: SparseForwardInterp,
    I::Value: ArrayRefValue<T::Element>,
    I::Error: From<ArrayError>,
    T: CompileTimeValue + PrettyPrint + HasArrayType,
    T::Element: CompileTimeValue,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        let index = |value| Ok::<_, I::Error>(interp.read(value)?.as_index()?);
        let indices = |values: &[SSAValue]| {
            values
                .iter()
                .copied()
                .map(index)
                .collect::<Result<Vec<_>, _>>()
        };
        let extent = |operand| {
            let value = index(operand)?;
            usize::try_from(value).map_err(|_| I::Error::from(ArrayError::InvalidExtent(value)))
        };
        let bound = |operand: &Option<SSAValue>| operand.map(index).transpose();
        // A static axis beyond `i64::MAX` exceeds every rank, so it stays out of bounds.
        let static_axis = |axis: usize| i64::try_from(axis).unwrap_or(i64::MAX);
        let size_value = |value| {
            i64::try_from(value)
                .map(I::Value::from_index)
                .map_err(|_| ArrayError::Size)
        };
        let (result, value) = match self {
            Self::NewRef {
                initial,
                ty,
                result,
            } => {
                let ty = ty
                    .as_array_ref_type()
                    .ok_or(ArrayError::ExpectedArrayRefType)?;
                let initial = interp.read(*initial)?.into_array()?;
                let reference = ArrayRef::new(ty.clone(), initial, I::Value::matches_element_type)?;
                (result, I::Value::from_array_ref(reference))
            }
            Self::Snapshot {
                reference,
                ty,
                result,
            } => {
                let ty = ty.as_array_type().ok_or(ArrayError::ExpectedArrayType)?;
                let reference = interp.read(*reference)?;
                let reference = reference.as_array_ref()?;
                let value = reference.snapshot()?;
                // The contents already satisfy the reference's element type,
                // so only a different target element type needs an element scan.
                if ty.element() == reference.ty().contents().element() {
                    ty.validate_shape(value.shape())?;
                } else {
                    ty.validate(&value, I::Value::matches_element_type)?;
                }
                (result, I::Value::from_array(value))
            }
            Self::Replace {
                reference,
                contents,
            } => {
                let contents = interp.read(*contents)?.into_array()?;
                interp.read(*reference)?.as_array_ref()?.replace(contents)?;
                return Ok(SparseForwardEffect::Next);
            }
            Self::FromElements {
                elements,
                result,
                ty,
            } => {
                let ty = ty.as_array_type().ok_or(ArrayError::ExpectedArrayType)?;
                let elements = interp.read_many(elements)?.into_iter().collect();
                let value = ty.array_from_elements(elements, I::Value::matches_element_type)?;
                (result, I::Value::from_array(value))
            }
            Self::Reshape {
                source,
                dynamic_extents,
                result,
                ty,
            } => {
                let ty = ty.as_array_type().ok_or(ArrayError::ExpectedArrayType)?;
                let source = interp.read(*source)?.into_array()?;
                let extents = dynamic_extents
                    .iter()
                    .copied()
                    .map(extent)
                    .collect::<Result<Vec<_>, _>>()?;
                let value = ty.reshape_array(source, &extents, I::Value::matches_element_type)?;
                (result, I::Value::from_array(value))
            }
            Self::Rank { source, result, .. } => (
                result,
                size_value(interp.read(*source)?.as_array()?.rank())?,
            ),
            Self::Dim {
                source,
                axis,
                result,
                ..
            } => (
                result,
                size_value(interp.read(*source)?.as_array()?.dim(index(*axis)?)?)?,
            ),
            Self::Len { source, result, .. } => (
                result,
                size_value(interp.read(*source)?.as_array()?.len()?)?,
            ),
            Self::Extract {
                source,
                indices: coordinates,
                result,
                ..
            } => {
                let source = interp.read(*source)?;
                (
                    result,
                    source.as_array()?.extract(&indices(coordinates)?)?.clone(),
                )
            }
            Self::Set {
                source,
                indices: coordinates,
                value,
                result,
                ..
            } => {
                let value = interp
                    .read(*source)?
                    .into_array()?
                    .set(&indices(coordinates)?, interp.read(*value)?)?;
                (result, I::Value::from_array(value))
            }
            Self::Slice {
                source,
                axis,
                start,
                stop,
                step,
                result,
                ..
            } => {
                let value = interp.read(*source)?.as_array()?.slice(
                    static_axis(*axis),
                    bound(start)?,
                    bound(stop)?,
                    index(*step)?,
                )?;
                (result, I::Value::from_array(value))
            }
            Self::Window {
                source,
                axis,
                start,
                size,
                result,
                ..
            } => {
                let value = interp.read(*source)?.as_array()?.window(
                    static_axis(*axis),
                    index(*start)?,
                    extent(*size)?,
                )?;
                (result, I::Value::from_array(value))
            }
            Self::Take {
                source,
                axis,
                indices,
                result,
                ..
            } => {
                let indices = interp.read(*indices)?;
                let indices = indices.as_array()?;
                indices.len()?;
                let indices = indices
                    .elements()
                    .iter()
                    .map(ArrayValue::as_index)
                    .collect::<Result<Vec<_>, _>>()?;
                let value = interp
                    .read(*source)?
                    .as_array()?
                    .take(static_axis(*axis), &indices)?;
                (result, I::Value::from_array(value))
            }
            Self::Splice {
                source,
                start,
                stop,
                replacement,
                result,
                ..
            } => {
                let replacement = interp.read(*replacement)?;
                let value = interp.read(*source)?.as_array()?.splice(
                    index(*start)?,
                    index(*stop)?,
                    replacement.as_array()?,
                )?;
                (result, I::Value::from_array(value))
            }
            Self::SetSlice {
                source,
                start,
                stop,
                step,
                replacement,
                result,
                ..
            } => {
                let replacement = interp.read(*replacement)?;
                let value = interp.read(*source)?.as_array()?.set_slice(
                    bound(start)?,
                    bound(stop)?,
                    index(*step)?,
                    replacement.as_array()?,
                )?;
                (result, I::Value::from_array(value))
            }
            Self::DeleteSlice {
                source,
                start,
                stop,
                step,
                result,
                ..
            } => {
                let value = interp.read(*source)?.as_array()?.delete_slice(
                    bound(start)?,
                    bound(stop)?,
                    index(*step)?,
                )?;
                (result, I::Value::from_array(value))
            }
            Self::Concat {
                lhs, rhs, result, ..
            } => {
                let rhs = interp.read(*rhs)?;
                let value = interp.read(*lhs)?.as_array()?.concat(rhs.as_array()?)?;
                (result, I::Value::from_array(value))
            }
            Self::Repeat {
                source,
                count,
                result,
                ..
            } => {
                let value = interp.read(*source)?.as_array()?.repeat(index(*count)?)?;
                (result, I::Value::from_array(value))
            }
        };
        interp.write(*result, value)?;
        Ok(SparseForwardEffect::Next)
    }
}
