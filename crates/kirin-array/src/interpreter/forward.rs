use kirin::prelude::{CompileTimeValue, PrettyPrint, SSAValue};
use kirin_interpreter::dialect::{SparseForwardEffect, SparseForwardInterp};

use super::{ArrayEval, ArrayRefValue, ArrayValue};
use crate::{Array, ArrayError, ArrayRef, DenseArray};

impl<I, T, V> ArrayEval<I, T> for V
where
    I: SparseForwardInterp<Value = V>,
    V: ArrayRefValue<T>,
    I::Error: From<ArrayError>,
    T: CompileTimeValue + PrettyPrint,
{
    fn eval_array(op: &Array<T>, interp: &mut I) -> Result<I::Effect, I::Error> {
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
        let bound = |operands: &[SSAValue]| match operands {
            [] => Ok(None),
            [value] => index(*value).map(Some),
            _ => Err(ArrayError::SliceBound.into()),
        };
        let size_value = |value| {
            i64::try_from(value)
                .map(V::from_index)
                .map_err(|_| ArrayError::Size)
        };
        let (result, value) = match op {
            Array::NewRef {
                initial,
                ty,
                result,
            } => {
                let ty = V::array_ref_type(ty).ok_or(ArrayError::ExpectedArrayRefType)?;
                let initial = interp.read(*initial)?.into_array()?;
                let reference = ArrayRef::new(ty.clone(), initial, V::matches_element_type)?;
                (result, V::from_array_ref(reference))
            }
            Array::Snapshot {
                reference,
                ty,
                result,
            } => {
                let ty = V::array_type(ty).ok_or(ArrayError::ExpectedArrayType)?;
                let reference = interp.read(*reference)?;
                let reference = reference.as_array_ref()?;
                let expected = reference.ty().contents().element();
                if ty.element() != expected {
                    return Err(ArrayError::SnapshotElementType {
                        expected: expected.to_string(),
                        actual: ty.element().to_string(),
                    }
                    .into());
                }
                let value = reference.snapshot()?;
                ty.validate_shape(value.shape())?;
                (result, V::from_array(value))
            }
            Array::Replace {
                reference,
                contents,
            } => {
                let contents = interp.read(*contents)?.into_array()?;
                interp.read(*reference)?.as_array_ref()?.replace(contents)?;
                return Ok(SparseForwardEffect::Next);
            }
            Array::FromElements {
                elements,
                result,
                ty,
            } => {
                let ty = V::array_type(ty).ok_or(ArrayError::ExpectedArrayType)?;
                let elements: Vec<_> = interp.read_many(elements)?.into_iter().collect();
                let shape = ty.static_shape()?;
                DenseArray::<V>::validate_element_count(&shape, elements.len())?;
                ty.validate_elements(&elements, V::matches_element_type)?;
                let value = match V::array_factory(ty.element()) {
                    Some(factory) => factory(ty.element(), shape, elements)?,
                    None => V::from_array(DenseArray::new(shape, elements)?),
                };
                (result, value)
            }
            Array::Reshape {
                source,
                dynamic_extents,
                result,
                ty,
            } => {
                let ty = V::array_type(ty).ok_or(ArrayError::ExpectedArrayType)?;
                let source = interp.read(*source)?.into_array()?;
                let extents = dynamic_extents
                    .iter()
                    .copied()
                    .map(extent)
                    .collect::<Result<Vec<_>, _>>()?;
                let value = ty.reshape_array(source, &extents, V::matches_element_type)?;
                (result, V::from_array(value))
            }
            Array::Rank { source, result, .. } => (
                result,
                size_value(interp.read(*source)?.array_shape()?.len())?,
            ),
            Array::Dim {
                source,
                axis,
                result,
                ..
            } => {
                let source = interp.read(*source)?;
                let shape = source.array_shape()?;
                let axis = DenseArray::<V>::axis_in(shape.len(), index(*axis)?)?;
                (result, size_value(shape[axis])?)
            }
            Array::Len { source, result, .. } => {
                let source = interp.read(*source)?;
                let shape = source.array_shape()?;
                let [len] = shape else {
                    return Err(ArrayError::Rank {
                        expected: 1,
                        actual: shape.len(),
                    }
                    .into());
                };
                (result, size_value(*len)?)
            }
            Array::Extract {
                source,
                indices: coordinates,
                result,
                ..
            } => {
                let source = interp.read(*source)?;
                let shape = source.array_shape()?;
                let offset = DenseArray::<V>::offset_in(shape, &indices(coordinates)?)?;
                (result, source.array_get_flat(offset)?)
            }
            Array::Set {
                source,
                indices: coordinates,
                value,
                result,
                ..
            } => {
                let source = interp.read(*source)?;
                let offset =
                    DenseArray::<V>::offset_in(source.array_shape()?, &indices(coordinates)?)?;
                (result, source.array_set_flat(offset, interp.read(*value)?)?)
            }
            Array::Slice {
                source,
                axis,
                start,
                stop,
                step,
                result,
                ..
            } => {
                let value = interp.read(*source)?.as_array()?.slice(
                    index(*axis)?,
                    bound(start)?,
                    bound(stop)?,
                    index(*step)?,
                )?;
                (result, V::from_array(value))
            }
            Array::Window {
                source,
                axis,
                start,
                size,
                result,
                ..
            } => {
                let value = interp.read(*source)?.as_array()?.window(
                    index(*axis)?,
                    index(*start)?,
                    extent(*size)?,
                )?;
                (result, V::from_array(value))
            }
            Array::Take {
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
                    .take(index(*axis)?, &indices)?;
                (result, V::from_array(value))
            }
            Array::Splice {
                source,
                start,
                stop,
                replacement,
                result,
                ..
            } => {
                let replacement = interp.read(*replacement)?;
                let replacement = replacement.as_array()?;
                let value = interp.read(*source)?.as_array()?.splice(
                    index(*start)?,
                    index(*stop)?,
                    &replacement,
                )?;
                (result, V::from_array(value))
            }
            Array::SetSlice {
                source,
                start,
                stop,
                step,
                replacement,
                result,
                ..
            } => {
                let replacement = interp.read(*replacement)?;
                let replacement = replacement.as_array()?;
                let value = interp.read(*source)?.as_array()?.set_slice(
                    bound(start)?,
                    bound(stop)?,
                    index(*step)?,
                    &replacement,
                )?;
                (result, V::from_array(value))
            }
            Array::DeleteSlice {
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
                (result, V::from_array(value))
            }
            Array::Concat {
                lhs, rhs, result, ..
            } => {
                let rhs = interp.read(*rhs)?;
                let rhs = rhs.as_array()?;
                let value = interp.read(*lhs)?.as_array()?.concat(&rhs)?;
                (result, V::from_array(value))
            }
            Array::Repeat {
                source,
                count,
                result,
                ..
            } => {
                let value = interp.read(*source)?.as_array()?.repeat(index(*count)?)?;
                (result, V::from_array(value))
            }
        };
        interp.write(*result, value)?;
        Ok(SparseForwardEffect::Next)
    }
}
