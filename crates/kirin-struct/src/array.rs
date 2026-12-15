//! Columnar storage for arrays of records.

use std::{fmt::Debug, sync::Arc};

use kirin_array::{
    ArrayError, DenseArray,
    interpreter::{ArrayBuffer, ArrayElementType, ArrayFactory, ArrayStorage, ArrayValue},
};

use crate::{StructType, StructValue, interpreter::RecordRepr};

/// An array element type that can name a record schema.
pub trait StructElementType: Sized {
    fn as_struct_type(&self) -> Option<&StructType<Self>>;
}

/// Stores each field in its own array using the field type's storage factory.
#[derive(Debug)]
pub struct StructBuffer<V, E> {
    ty: Arc<StructType<E>>,
    shape: Box<[usize]>,
    len: usize,
    columns: Vec<V>,
}

impl<V, E> StructBuffer<V, E>
where
    V: ArrayValue + RecordRepr<FieldType = E>,
    E: ArrayElementType<V>,
{
    /// Pack records of one schema. Fields without a factory use dense value storage.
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
        // Records built from the same schema share it, so most rows match by pointer.
        let mut schema: Option<Arc<StructType<E>>> = None;
        for (index, value) in values.into_iter().enumerate() {
            let record = value
                .into_struct()
                .ok()
                .filter(|record| match &schema {
                    Some(schema) => {
                        Arc::ptr_eq(record.schema(), schema) || record.ty() == &**schema
                    }
                    None => record.ty() == ty,
                })
                .ok_or_else(|| ArrayError::ElementType {
                    index,
                    expected: ty.to_string(),
                })?;
            if schema.is_none() {
                schema = Some(record.schema().clone());
            }
            for (column, field) in fields.iter_mut().zip(record.into_fields()) {
                column.push(field);
            }
        }
        let columns = ty
            .fields()
            .iter()
            .zip(fields)
            .map(|(field, elements)| match field.ty().typed_factory() {
                Some(pack) => pack(field.ty(), shape.clone(), elements),
                None => DenseArray::new(shape.clone(), elements).map(V::from_array),
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            ty: schema.unwrap_or_else(|| Arc::new(ty.clone())),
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
    E: Debug + Send + Sync,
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
