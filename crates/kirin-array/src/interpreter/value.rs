use crate::{ArrayError, ArrayRef, DenseArray};

/// Embed arrays and `i64` indices into a language's value domain.
pub trait ArrayValue: Clone {
    fn as_array(&self) -> Result<&DenseArray<Self>, ArrayError>;
    fn into_array(self) -> Result<DenseArray<Self>, ArrayError>;
    fn from_array(array: DenseArray<Self>) -> Self;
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
}
