use std::fmt::Debug;

use crate::{ArrayError, DenseArray};

/// An immutable CPU buffer that can reconstruct one interpreter value at a time.
/// The shape is fixed, and each flat index within it has an element in row-major
/// order. Out-of-bounds reads return `None`.
pub trait ArrayBuffer<V>: Debug + Send + Sync {
    fn shape(&self) -> &[usize];
    fn get_flat(&self, index: usize) -> Option<V>;
}

pub(super) trait TypedBuffer<V>: ArrayBuffer<V> {
    fn len(&self) -> usize;
    /// Build a `DenseArray<V>` copy. Nothing is cached, so the buffer never holds
    /// a second copy of its elements.
    fn to_values(&self) -> Result<DenseArray<V>, ArrayError>;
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

/// A buffer with its element count, so reads past the shape return `None`.
#[derive(Debug)]
pub(super) struct SizedBuffer<B> {
    pub(super) buffer: B,
    pub(super) len: usize,
}

impl<V: Debug + Send + Sync, B: ArrayBuffer<V>> ArrayBuffer<V> for SizedBuffer<B> {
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

impl<V: Debug + Send + Sync, B: ArrayBuffer<V>> TypedBuffer<V> for SizedBuffer<B> {
    fn len(&self) -> usize {
        self.len
    }

    fn to_values(&self) -> Result<DenseArray<V>, ArrayError> {
        let mut values = DenseArray::reserve(self.len)?;
        for index in 0..self.len {
            values.push(
                self.get_flat(index)
                    .ok_or(ArrayError::MissingBufferElement { index })?,
            );
        }
        DenseArray::new(self.shape(), values)
    }
}
