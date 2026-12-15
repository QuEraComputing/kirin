use std::sync::Arc;

use crate::{StructError, StructType};

/// An immutable runtime record whose values are stored in schema order.
///
/// The schema is shared, so cloning a record or rebuilding one from stored
/// columns does not copy it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StructValue<V, E> {
    ty: Arc<StructType<E>>,
    fields: Vec<V>,
}

impl<V, E> StructValue<V, E> {
    pub fn new(
        ty: impl Into<Arc<StructType<E>>>,
        fields: Vec<V>,
        mut matches_field_type: impl FnMut(&V, &E) -> bool,
    ) -> Result<Self, StructError> {
        let ty = ty.into();
        if fields.len() != ty.fields().len() {
            return Err(StructError::Arity {
                expected: ty.fields().len(),
                actual: fields.len(),
            });
        }
        for (field, value) in ty.fields().iter().zip(&fields) {
            if !matches_field_type(value, field.ty()) {
                return Err(StructError::FieldType {
                    field: field.name().to_owned(),
                });
            }
        }
        Ok(Self { ty, fields })
    }

    /// Rebuild a record from fields that were checked against `ty` when stored.
    #[cfg(feature = "array")]
    pub(crate) fn from_parts(ty: Arc<StructType<E>>, fields: Vec<V>) -> Self {
        debug_assert_eq!(fields.len(), ty.fields().len());
        Self { ty, fields }
    }

    pub fn ty(&self) -> &StructType<E> {
        &self.ty
    }

    #[cfg(feature = "array")]
    pub(crate) fn schema(&self) -> &Arc<StructType<E>> {
        &self.ty
    }

    pub fn fields(&self) -> &[V] {
        &self.fields
    }

    pub fn into_fields(self) -> Vec<V> {
        self.fields
    }

    pub fn get(&self, name: &str) -> Option<&V> {
        self.ty
            .fields()
            .iter()
            .position(|field| field.name() == name)
            .map(|index| &self.fields[index])
    }
}
