use kirin::prelude::{CompileTimeValue, PrettyPrint};
use kirin_interpreter::dialect::{SparseForwardEffect, SparseForwardInterp};

use crate::interpreter::{ArrayRefEval, ArrayRefValue};
use crate::{ArrayError, ArrayRef, ArrayRefOps, HasArrayType};

impl<I, T, V> ArrayRefEval<I, T> for V
where
    I: SparseForwardInterp<Value = V>,
    V: ArrayRefValue<T::Element>,
    I::Error: From<ArrayError>,
    T: CompileTimeValue + PrettyPrint + HasArrayType,
    T::Element: CompileTimeValue,
{
    fn eval_array_ref(op: &ArrayRefOps<T>, interp: &mut I) -> Result<I::Effect, I::Error> {
        let (result, value) = match op {
            ArrayRefOps::NewRef {
                initial,
                ty,
                result,
            } => {
                let ty = ty
                    .as_array_ref_type()
                    .ok_or(ArrayError::ExpectedArrayRefType)?;
                let initial = interp.read(*initial)?.into_array()?;
                let reference = ArrayRef::new(ty.clone(), initial, V::matches_element_type)?;
                (result, V::from_array_ref(reference))
            }
            ArrayRefOps::Snapshot {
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
                    ty.validate(&value, V::matches_element_type)?;
                }
                (result, V::from_array(value))
            }
            ArrayRefOps::Replace {
                reference,
                contents,
            } => {
                let contents = interp.read(*contents)?.into_array()?;
                interp.read(*reference)?.as_array_ref()?.replace(contents)?;
                return Ok(SparseForwardEffect::Next);
            }
        };
        interp.write(*result, value)?;
        Ok(SparseForwardEffect::Next)
    }
}
