use std::{fmt::Debug, sync::Arc};

use crate::{ArrayError, DenseArray};

/// An immutable CPU buffer that can reconstruct one interpreter value at a time.
/// The shape is fixed, and each flat index within it has an element in row-major
/// order. Out-of-bounds reads return `None`.
pub trait ArrayBuffer<V>: Debug + Send + Sync {
    fn shape(&self) -> &[usize];
    fn get_flat(&self, index: usize) -> Option<V>;
}

/// The shared buffer behind typed `ArrayStorage`.
pub(super) trait TypedBuffer<'a, V>: ArrayBuffer<V> {
    fn len(&self) -> usize;

    /// Copy this buffer with one element replaced, keeping its representation.
    /// Returns the value when this buffer cannot hold it.
    fn with_flat(&self, index: usize, value: V) -> Result<Arc<dyn TypedBuffer<'a, V> + 'a>, V>;

    /// Build a temporary `DenseArray<V>` with every element of this buffer.
    fn materialize(&self) -> Result<DenseArray<V>, ArrayError> {
        let mut values = DenseArray::reserve(self.len())?;
        for index in 0..self.len() {
            values.push(
                self.get_flat(index)
                    .ok_or(ArrayError::MissingBufferElement { index })?,
            );
        }
        DenseArray::new(self.shape(), values)
    }
}

#[derive(Debug)]
pub(super) struct NativeBuffer<T>(pub(super) DenseArray<T>);

impl<T, V> ArrayBuffer<V> for NativeBuffer<T>
where
    T: Clone + Debug + Send + Sync,
    V: From<T>,
{
    fn shape(&self) -> &[usize] {
        self.0.shape()
    }

    fn get_flat(&self, index: usize) -> Option<V> {
        self.0.elements().get(index).cloned().map(V::from)
    }
}

impl<'a, T, V> TypedBuffer<'a, V> for NativeBuffer<T>
where
    T: TryFrom<V> + Clone + Debug + Send + Sync + 'a,
    V: From<T> + Clone,
{
    fn len(&self) -> usize {
        self.0.elements().len()
    }

    fn with_flat(&self, index: usize, value: V) -> Result<Arc<dyn TypedBuffer<'a, V> + 'a>, V> {
        let Ok(element) = T::try_from(value.clone()) else {
            return Err(value);
        };
        match self.0.clone().set_flat(index, element) {
            Ok(buffer) => Ok(Arc::new(Self(buffer))),
            Err(_) => Err(value),
        }
    }
}

/// A buffer supplied through `ArrayStorage::from_buffer`, with its element count.
#[derive(Debug)]
pub(super) struct CustomBuffer<B> {
    pub(super) buffer: B,
    pub(super) len: usize,
}

impl<V, B: ArrayBuffer<V>> ArrayBuffer<V> for CustomBuffer<B> {
    fn shape(&self) -> &[usize] {
        self.buffer.shape()
    }

    fn get_flat(&self, index: usize) -> Option<V> {
        if index < self.len {
            self.buffer.get_flat(index)
        } else {
            None
        }
    }
}

impl<'a, V, B: ArrayBuffer<V> + 'a> TypedBuffer<'a, V> for CustomBuffer<B> {
    fn len(&self) -> usize {
        self.len
    }

    fn with_flat(&self, _index: usize, value: V) -> Result<Arc<dyn TypedBuffer<'a, V> + 'a>, V> {
        Err(value)
    }
}
