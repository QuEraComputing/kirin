use std::borrow::Cow;

use super::ArrayFactory;
use crate::{ArrayError, ArrayRef, DenseArray};

/// Embed arrays and `i64` indices into a language's value domain.
pub trait ArrayValue: Clone {
    /// Borrow the elements as interpreter values. Specialized storage may
    /// return a temporary copy instead.
    fn as_array(&self) -> Result<Cow<'_, DenseArray<Self>>, ArrayError>;
    fn into_array(self) -> Result<DenseArray<Self>, ArrayError>;
    fn from_array(array: DenseArray<Self>) -> Self;

    /// Read shape metadata without materializing values.
    fn array_shape(&self) -> Result<&[usize], ArrayError>;

    /// Read one element at a row-major offset. The evaluator checks coordinates.
    fn array_get_flat(&self, index: usize) -> Result<Self, ArrayError> {
        self.as_array()?
            .elements()
            .get(index)
            .cloned()
            .ok_or(ArrayError::MissingBufferElement { index })
    }

    /// Replace one element at a row-major offset. The evaluator checks
    /// coordinates. Specialized storage can keep its representation.
    fn array_set_flat(self, index: usize, value: Self) -> Result<Self, ArrayError> {
        self.into_array()?
            .set_flat(index, value)
            .map(Self::from_array)
    }

    fn as_index(&self) -> Result<i64, ArrayError>;
    fn from_index(index: i64) -> Self;
}

/// Embed shared references whose element type is `E` in a language's value
/// domain. Every element check, in both directions between references and
/// arrays, uses [`matches_element_type`](Self::matches_element_type).
pub trait ArrayRefValue<E>: ArrayValue {
    fn as_array_ref(&self) -> Result<&ArrayRef<Self, E>, ArrayError>;
    fn from_array_ref(reference: ArrayRef<Self, E>) -> Self;
    fn matches_element_type(&self, ty: &E) -> bool;

    /// Select specialized CPU storage for `array.from_elements` with this
    /// element type. The evaluator checks the elements with
    /// `matches_element_type` first. `None` stores `DenseArray<Self>`.
    fn array_factory(element: &E) -> Option<ArrayFactory<Self, E>> {
        let _ = element;
        None
    }
}
