//! Columnar storage for arrays of records.

use std::fmt::Debug;

use kirin_array::{
    ArrayError, DenseArray,
    interpreter::{ArrayBuffer, ArrayElementType, ArrayValue},
};

use crate::{StructType, StructValue, interpreter::RecordValue};

/// Stores each field in its own array using the field type's storage factory.
#[derive(Debug)]
pub struct StructBuffer<V, E> {
    ty: StructType<E>,
    shape: Box<[usize]>,
    len: usize,
    columns: Vec<V>,
    make_record: fn(&StructType<E>, Vec<V>) -> Option<V>,
}

impl<V: ArrayValue, E: ArrayElementType<V>> StructBuffer<V, E> {
    /// Pack records of one schema. Fields without a factory use dense value storage.
    pub fn pack<T>(
        ty: &StructType<E>,
        shape: Box<[usize]>,
        values: Vec<V>,
    ) -> Result<Self, ArrayError>
    where
        V: RecordValue<T, FieldType = E>,
    {
        let len = DenseArray::<V>::element_count(&shape)?;
        if len != values.len() {
            return Err(ArrayError::ElementCount {
                expected: len,
                actual: values.len(),
            });
        }
        let mut fields: Vec<_> = ty
            .fields()
            .iter()
            .map(|_| Vec::with_capacity(len))
            .collect();
        for (index, value) in values.iter().enumerate() {
            let record = value
                .as_struct()
                .filter(|record| record.ty() == ty)
                .ok_or_else(|| ArrayError::ElementType {
                    index,
                    expected: ty.to_string(),
                })?;
            for (column, field) in fields.iter_mut().zip(record.fields()) {
                column.push(field.clone());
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
            ty: ty.clone(),
            shape,
            len,
            columns,
            make_record: |ty, fields| {
                StructValue::new(ty.clone(), fields, V::matches_field_type)
                    .ok()
                    .map(V::from_struct)
            },
        })
    }

    /// Field buffers in schema order.
    pub fn columns(&self) -> &[V] {
        &self.columns
    }
}

impl<V, E> ArrayBuffer<V> for StructBuffer<V, E>
where
    V: ArrayValue + Debug + Send + Sync,
    E: Debug + Send + Sync,
{
    fn shape(&self) -> &[usize] {
        &self.shape
    }

    fn get_flat(&self, index: usize) -> Option<V> {
        if index >= self.len {
            return None;
        }
        let fields = self
            .columns
            .iter()
            .map(|column| column.array_get_flat(index))
            .collect::<Result<_, _>>()
            .ok()?;
        (self.make_record)(&self.ty, fields)
    }
}
