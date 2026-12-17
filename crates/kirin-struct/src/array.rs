//! Columnar storage for arrays of records.

use std::fmt::Debug;

use kirin::prelude::CompileTimeValue;
use kirin_array::{
    ArrayError, DenseArray,
    interpreter::{ArrayBuffer, ArrayFactory, ArrayRefValue, ArrayStorage, ArrayValue},
};

use crate::{RecordRepr, StructType, StructValue};

/// An array element type that can name a record schema.
pub trait StructElementType: Sized {
    fn as_struct_type(&self) -> Option<&StructType<Self>>;
}

/// Stores each field in its own array, using the storage the value domain
/// selects for the field type.
#[derive(Debug)]
pub struct StructBuffer<V, E> {
    ty: StructType<E>,
    shape: Box<[usize]>,
    len: usize,
    columns: Vec<V>,
}

impl<V, E> StructBuffer<V, E>
where
    V: ArrayRefValue<E> + RecordRepr<FieldType = E>,
    E: CompileTimeValue,
{
    /// Pack records of one schema. Each field uses the storage the value domain
    /// selects through [`ArrayRefValue::array_factory`]; fields without a
    /// factory use dense value storage.
    ///
    /// `values` holds one record per element of `shape` in row-major order, as
    /// an [`ArrayFactory`] receives them.
    pub fn pack(
        ty: &StructType<E>,
        shape: Box<[usize]>,
        values: Vec<V>,
    ) -> Result<Self, ArrayError> {
        let len = values.len();
        let mut fields: Vec<_> = ty
            .fields()
            .iter()
            .map(|_| Vec::with_capacity(len))
            .collect();
        // Records built from the same schema share it, so the comparison
        // usually stops at the shared pointer.
        for (index, value) in values.into_iter().enumerate() {
            let record = value
                .into_struct()
                .ok()
                .filter(|record| record.ty() == ty)
                .ok_or_else(|| ArrayError::ElementType {
                    index,
                    expected: ty.to_string(),
                })?;
            // Record fields are shared, so each column takes a clone.
            for (column, field) in fields.iter_mut().zip(record.fields()) {
                column.push(field.clone());
            }
        }
        let columns = ty
            .fields()
            .iter()
            .zip(fields)
            .map(|(field, elements)| match V::array_factory(field.ty()) {
                Some(pack) => pack(field.ty(), shape.clone(), elements),
                None => DenseArray::new(shape.clone(), elements).map(V::from_array),
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            ty: ty.clone(),
            shape,
            len,
            columns,
        })
    }

    /// A factory that packs records whose element type names a schema.
    pub fn factory<'a>() -> ArrayFactory<V, E>
    where
        V: From<ArrayStorage<'a, V, E>> + Debug + Send + Sync + 'a,
        E: StructElementType + Send + Sync + 'a,
    {
        |element, shape, values| {
            let ty =
                element
                    .as_struct_type()
                    .ok_or_else(|| ArrayError::UnsupportedElementType {
                        element: element.to_string(),
                    })?;
            let buffer = Self::pack(ty, shape, values)?;
            ArrayStorage::from_buffer(element.clone(), buffer).map(V::from)
        }
    }

    /// Field buffers in schema order.
    pub fn columns(&self) -> &[V] {
        &self.columns
    }
}

impl<V, E> ArrayBuffer<V> for StructBuffer<V, E>
where
    V: ArrayValue + RecordRepr<FieldType = E> + Debug + Send + Sync,
    E: Clone + Debug + Send + Sync,
{
    fn shape(&self) -> &[usize] {
        &self.shape
    }

    fn get_flat(&self, index: usize) -> Option<V> {
        // Columns cannot answer this for a schema without fields.
        if index >= self.len {
            return None;
        }
        // Every column was built for `shape`, and the fields were checked when
        // packed, so an in-bounds read fails only if a field factory broke the
        // `ArrayBuffer` contract.
        let mut fields = Vec::with_capacity(self.columns.len());
        for column in &self.columns {
            fields.push(column.array_get_flat(index).ok()?);
        }
        Some(V::from_struct(StructValue::from_parts(
            self.ty.clone(),
            fields,
        )))
    }
}
