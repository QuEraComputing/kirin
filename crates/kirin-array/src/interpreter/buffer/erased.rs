use std::{fmt::Debug, sync::OnceLock};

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
    fn as_values(&self) -> Result<&DenseArray<V>, ArrayError>;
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

#[derive(Debug)]
pub(super) struct CachedBuffer<B, V> {
    pub(super) buffer: B,
    pub(super) len: usize,
    pub(super) values: OnceLock<Result<DenseArray<V>, ArrayError>>,
}

impl<V: Debug + Send + Sync, B: ArrayBuffer<V>> ArrayBuffer<V> for CachedBuffer<B, V> {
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

impl<V: Debug + Send + Sync, B: ArrayBuffer<V>> TypedBuffer<V> for CachedBuffer<B, V> {
    fn len(&self) -> usize {
        self.len
    }

    fn as_values(&self) -> Result<&DenseArray<V>, ArrayError> {
        self.values
            .get_or_init(|| {
                let mut values = DenseArray::reserve(self.len)?;
                for index in 0..self.len {
                    values.push(
                        self.get_flat(index)
                            .ok_or(ArrayError::MissingBufferElement { index })?,
                    );
                }
                DenseArray::new(self.shape(), values)
            })
            .as_ref()
            .map_err(Clone::clone)
    }
}
