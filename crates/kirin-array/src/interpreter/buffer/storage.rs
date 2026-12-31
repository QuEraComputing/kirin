use std::{borrow::Cow, fmt::Debug, sync::Arc};

use kirin::ir::CompileTimeValue;

use super::erased::{ArrayBuffer, CustomBuffer, NativeBuffer, TypedBuffer};
use crate::{ArrayError, DenseArray};

/// Builds an array from its declared element type and checked shape and operands.
pub type ArrayFactory<V, E> = fn(&E, Box<[usize]>, Vec<V>) -> Result<V, ArrayError>;

/// Backing storage for an interpreter array, with an erased handle for buffers
/// that can represent elements without storing interpreter values.
#[derive(Debug, Clone)]
pub struct ArrayStorage<'a, V, E>(Buffer<'a, V, E>);

#[derive(Debug, Clone)]
enum Buffer<'a, V, E> {
    Values(DenseArray<V>),
    Typed {
        element_type: E,
        buffer: Arc<dyn TypedBuffer<'a, V> + 'a>,
    },
}

impl<'a, V, E> ArrayStorage<'a, V, E> {
    pub fn values(buffer: DenseArray<V>) -> Self {
        Self(Buffer::Values(buffer))
    }

    /// Wrap existing native storage without copying its elements.
    /// The caller supplies the language type represented by `T`.
    pub fn typed<T>(element_type: E, buffer: DenseArray<T>) -> Self
    where
        T: TryFrom<V> + Clone + Debug + Send + Sync + 'a,
        V: From<T> + Clone,
    {
        Self(Buffer::Typed {
            element_type,
            buffer: Arc::new(NativeBuffer(buffer)),
        })
    }

    /// Wrap a custom buffer, such as columns for a record type.
    pub fn from_buffer<B>(element_type: E, buffer: B) -> Result<Self, ArrayError>
    where
        B: ArrayBuffer<V> + 'a,
    {
        let len = DenseArray::<V>::element_count(buffer.shape())?;
        Ok(Self(Buffer::Typed {
            element_type,
            buffer: Arc::new(CustomBuffer { buffer, len }),
        }))
    }

    /// Build runtime values backed by `DenseArray<T>` from scalar operands.
    pub fn typed_factory<T>() -> ArrayFactory<V, E>
    where
        T: TryFrom<V> + Clone + Debug + Send + Sync + 'a,
        V: From<T> + From<Self> + Clone,
        E: CompileTimeValue,
    {
        |element_type, shape, values| {
            let elements = values
                .into_iter()
                .enumerate()
                .map(|(index, value)| {
                    T::try_from(value).map_err(|_| ArrayError::ElementType {
                        index,
                        expected: element_type.to_string(),
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Self::typed(element_type.clone(), DenseArray::new(shape, elements)?).into())
        }
    }

    pub fn element_type(&self) -> Option<E>
    where
        E: Clone,
    {
        match &self.0 {
            Buffer::Values(_) => None,
            Buffer::Typed { element_type, .. } => Some(element_type.clone()),
        }
    }

    pub fn shape(&self) -> &[usize] {
        match &self.0 {
            Buffer::Values(buffer) => buffer.shape(),
            Buffer::Typed { buffer, .. } => buffer.shape(),
        }
    }

    /// Read one logical element without materializing the buffer.
    pub fn get_flat(&self, index: usize) -> Option<V>
    where
        V: Clone,
    {
        match &self.0 {
            Buffer::Values(buffer) => buffer.elements().get(index).cloned(),
            Buffer::Typed { buffer, .. } => buffer.get_flat(index),
        }
    }

    /// Borrow value storage, or build a temporary copy of a typed buffer.
    /// The copy is not kept, so the storage does not grow a second buffer.
    pub fn as_values(&self) -> Result<Cow<'_, DenseArray<V>>, ArrayError>
    where
        V: Clone,
    {
        match &self.0 {
            Buffer::Values(buffer) => Ok(Cow::Borrowed(buffer)),
            Buffer::Typed { buffer, .. } => buffer.materialize().map(Cow::Owned),
        }
    }

    pub fn into_values(self) -> Result<DenseArray<V>, ArrayError> {
        match self.0 {
            Buffer::Values(buffer) => Ok(buffer),
            Buffer::Typed { buffer, .. } => buffer.materialize(),
        }
    }

    /// Replace the element at a row-major offset. A typed buffer stays typed
    /// when it can hold the value; otherwise the result stores values.
    pub fn set_flat(self, index: usize, value: V) -> Result<Self, ArrayError>
    where
        V: Clone,
    {
        let extent = DenseArray::<V>::element_count(self.shape())?;
        if index >= extent {
            let index = i64::try_from(index).unwrap_or(i64::MAX);
            return Err(ArrayError::Index { index, extent });
        }
        match self.0 {
            Buffer::Values(buffer) => buffer.set_flat(index, value).map(Self::values),
            Buffer::Typed {
                element_type,
                buffer,
            } => match buffer.with_flat(index, value) {
                Ok(buffer) => Ok(Self(Buffer::Typed {
                    element_type,
                    buffer,
                })),
                Err(value) => buffer
                    .materialize()?
                    .set_flat(index, value)
                    .map(Self::values),
            },
        }
    }
}

/// Storages are equal when their shapes and their elements as interpreter
/// values are equal. The element type and the representation are not compared,
/// so typed storage equals value storage with the same elements and equality
/// stays transitive. Comparing two handles to one typed buffer reads no elements.
impl<V: PartialEq, E> PartialEq for ArrayStorage<'_, V, E> {
    fn eq(&self, other: &Self) -> bool {
        if self.shape() != other.shape() {
            return false;
        }
        match (&self.0, &other.0) {
            (Buffer::Values(lhs), Buffer::Values(rhs)) => lhs == rhs,
            (Buffer::Typed { buffer: lhs, .. }, Buffer::Typed { buffer: rhs, .. }) => {
                Arc::ptr_eq(lhs, rhs)
                    || (0..lhs.len()).all(|index| {
                        matches!((lhs.get_flat(index), rhs.get_flat(index)), (Some(lhs), Some(rhs)) if lhs == rhs)
                    })
            }
            (Buffer::Typed { buffer: lhs, .. }, Buffer::Values(rhs))
            | (Buffer::Values(rhs), Buffer::Typed { buffer: lhs, .. }) => rhs
                .elements()
                .iter()
                .enumerate()
                .all(|(index, rhs)| lhs.get_flat(index).as_ref() == Some(rhs)),
        }
    }
}
