use kirin::ir::CompileTimeValue;

use super::ArrayFactory;
use crate::{ArrayError, ArrayRef, ArrayRefType, ArrayType, DenseArray};

/// Connect a language's element type to its CPU array representation.
pub trait ArrayElementType<V>: CompileTimeValue {
    /// Select a CPU factory for specialized storage. `None` uses `DenseArray<V>`.
    fn typed_factory(&self) -> Option<ArrayFactory<V, Self>> {
        None
    }
}

/// Embed arrays and indices into a language's value domain.
pub trait ArrayValue: Clone {
    fn into_array(self) -> Result<DenseArray<Self>, ArrayError>;
    fn from_array(array: DenseArray<Self>) -> Self;

    /// Read shape metadata. Specialized storage can do this without materializing values.
    fn array_shape(&self) -> Result<&[usize], ArrayError>;

    /// Read one element at a row-major offset. The evaluator checks coordinates.
    fn array_get_flat(&self, index: usize) -> Result<Self, ArrayError>;

    fn as_index(&self) -> Result<i64, ArrayError>;
    fn from_index(index: i64) -> Self;
}

/// Connect a language's value domain to its array types. Element checks
/// follow the language's compatibility rules. This is all that array value
/// operations need; references are a separate opt-in ([`ArrayRefValue`]).
pub trait ArrayTypedValue<T>: ArrayValue {
    type Element: ArrayElementType<Self>;

    fn array_type(ty: &T) -> Option<&ArrayType<Self::Element>>;
    fn matches_element_type(&self, ty: &Self::Element) -> bool;
}

/// Embed shared references in a language's value domain.
pub trait ArrayRefValue<T>: ArrayTypedValue<T> {
    fn as_array_ref(&self) -> Result<&ArrayRef<Self, Self::Element>, ArrayError>;
    fn from_array_ref(reference: ArrayRef<Self, Self::Element>) -> Self;
    fn array_ref_type(ty: &T) -> Option<&ArrayRefType<Self::Element>>;
}
