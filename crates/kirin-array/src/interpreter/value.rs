use super::ArrayFactory;
use crate::{ArrayError, ArrayRef, DenseArray};

/// Embed arrays and `i64` indices into a language's value domain.
pub trait ArrayValue: Clone {
    fn into_array(self) -> Result<DenseArray<Self>, ArrayError>;
    fn from_array(array: DenseArray<Self>) -> Self;

    /// Read shape metadata without materializing values.
    fn array_shape(&self) -> Result<&[usize], ArrayError>;

    /// Read one element at a row-major offset. The evaluator checks
    /// coordinates. Required so that specialized storage, such as
    /// `ArrayStorage::get_flat`, is never bypassed by a full copy.
    fn array_get_flat(&self, index: usize) -> Result<Self, ArrayError>;

    /// Replace one element at a row-major offset. The evaluator checks
    /// coordinates. Specialized storage can keep its representation, as
    /// `ArrayStorage::set_flat` does.
    fn array_set_flat(self, index: usize, value: Self) -> Result<Self, ArrayError>;

    fn as_index(&self) -> Result<i64, ArrayError>;
    fn from_index(index: i64) -> Self;
}

/// Connect a language's value domain to array elements of type `E`. This is
/// all that array value operations need; references are a separate opt-in
/// ([`ArrayRefValue`]). The IR type's [`HasArrayType`](crate::HasArrayType)
/// supplies the array types themselves.
pub trait ArrayTypedValue<E>: ArrayValue {
    /// Whether this value is an element of type `ty` under the language's
    /// compatibility rules. Every element check uses it.
    fn matches_element_type(&self, ty: &E) -> bool;

    /// Select specialized CPU storage for `array.from_elements` with this
    /// element type. The evaluator checks the elements with
    /// `matches_element_type` first. `None` stores `DenseArray<Self>`.
    fn array_factory(element: &E) -> Option<ArrayFactory<Self, E>> {
        let _ = element;
        None
    }
}

/// Embed shared references whose element type is `E` in a language's value
/// domain. Every element check, in both directions between references and
/// arrays, uses [`matches_element_type`](ArrayTypedValue::matches_element_type).
pub trait ArrayRefValue<E>: ArrayTypedValue<E> {
    fn as_array_ref(&self) -> Result<&ArrayRef<Self, E>, ArrayError>;
    fn from_array_ref(reference: ArrayRef<Self, E>) -> Self;
}
