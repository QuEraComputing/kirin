use std::sync::Arc;

use crate::ArrayError;

/// An immutable array with contiguous, row-major storage.
/// Clones share the shape and the backing elements without allocating, and
/// updates preserve earlier snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "DenseArrayParts<V>")
)]
pub struct DenseArray<V> {
    shape: Arc<[usize]>,
    elements: Arc<Vec<V>>,
}

/// The serialized fields of a `DenseArray`, checked before construction.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct DenseArrayParts<V> {
    shape: Box<[usize]>,
    elements: Vec<V>,
}

#[cfg(feature = "serde")]
impl<V> TryFrom<DenseArrayParts<V>> for DenseArray<V> {
    type Error = ArrayError;

    fn try_from(parts: DenseArrayParts<V>) -> Result<Self, Self::Error> {
        Self::new(parts.shape, parts.elements)
    }
}

impl<V> DenseArray<V> {
    pub fn new(shape: impl Into<Arc<[usize]>>, elements: Vec<V>) -> Result<Self, ArrayError> {
        let shape = shape.into();
        Self::validate_element_count(&shape, elements.len())?;
        Ok(Self {
            shape,
            elements: Arc::new(elements),
        })
    }

    /// Change the shape while retaining the same shared element buffer.
    pub fn reshape(mut self, shape: impl Into<Arc<[usize]>>) -> Result<Self, ArrayError> {
        let shape = shape.into();
        Self::validate_element_count(&shape, self.elements.len())?;
        self.shape = shape;
        Ok(self)
    }

    pub fn shape(&self) -> &[usize] {
        &self.shape
    }

    pub fn elements(&self) -> &[V] {
        &self.elements
    }

    /// Whether this handle uniquely owns the element buffer.
    pub fn is_unique(&self) -> bool {
        Arc::strong_count(&self.elements) == 1
    }

    pub fn rank(&self) -> usize {
        self.shape.len()
    }

    pub fn dim(&self, axis: i64) -> Result<usize, ArrayError> {
        Ok(self.shape()[self.axis(axis)?])
    }

    pub fn extract(&self, indices: &[i64]) -> Result<&V, ArrayError> {
        Ok(&self.elements()[Self::offset_in(self.shape(), indices)?])
    }

    pub(crate) fn element_count(shape: &[usize]) -> Result<usize, ArrayError> {
        if shape.contains(&0) {
            return Ok(0);
        }
        shape.iter().try_fold(1usize, |count, &extent| {
            count.checked_mul(extent).ok_or(ArrayError::Size)
        })
    }

    pub(crate) fn validate_element_count(shape: &[usize], actual: usize) -> Result<(), ArrayError> {
        let expected = Self::element_count(shape)?;
        if expected != actual {
            return Err(ArrayError::ElementCount { expected, actual });
        }
        Ok(())
    }

    pub(crate) fn reserve(count: usize) -> Result<Vec<V>, ArrayError> {
        let mut elements = Vec::new();
        elements
            .try_reserve_exact(count)
            .map_err(|_| ArrayError::Size)?;
        Ok(elements)
    }

    pub(super) fn require_rank(&self, expected: usize) -> Result<(), ArrayError> {
        let actual = self.rank();
        if actual == expected {
            Ok(())
        } else {
            Err(ArrayError::Rank { expected, actual })
        }
    }

    pub(super) fn signed_position(index: i64, extent: usize) -> i128 {
        let index = i128::from(index);
        if index < 0 {
            extent as i128 + index
        } else {
            index
        }
    }

    pub(super) fn checked_index(index: i64, extent: usize) -> Result<usize, ArrayError> {
        let position = Self::signed_position(index, extent);
        usize::try_from(position)
            .ok()
            .filter(|&position| position < extent)
            .ok_or(ArrayError::Index { index, extent })
    }

    pub(super) fn axis(&self, axis: i64) -> Result<usize, ArrayError> {
        Self::axis_in(self.rank(), axis)
    }

    pub(crate) fn axis_in(rank: usize, axis: i64) -> Result<usize, ArrayError> {
        Self::checked_index(axis, rank).map_err(|_| ArrayError::Axis { axis, rank })
    }

    pub(crate) fn offset_in(shape: &[usize], indices: &[i64]) -> Result<usize, ArrayError> {
        if shape.len() != indices.len() {
            return Err(ArrayError::Rank {
                expected: indices.len(),
                actual: shape.len(),
            });
        }
        // Validate every coordinate before doing stride arithmetic. An empty
        // axis makes every coordinate invalid even if other axes are huge.
        for (&index, &extent) in indices.iter().zip(shape) {
            Self::checked_index(index, extent)?;
        }
        Ok(indices
            .iter()
            .zip(shape)
            .fold(0, |offset, (&index, &extent)| {
                offset * extent + Self::signed_position(index, extent) as usize
            }))
    }
}

impl<V: Clone> DenseArray<V> {
    /// Update one element, in place only when no other handle shares the
    /// buffer. An interpreter operand is always shared with its environment,
    /// so `array.set` copies the buffer and costs O(n).
    pub fn set(self, indices: &[i64], value: V) -> Result<Self, ArrayError> {
        let offset = Self::offset_in(self.shape(), indices)?;
        self.set_flat(offset, value)
    }

    /// Replace the element at a row-major offset. The elements are copied first
    /// when another handle shares the buffer.
    pub fn set_flat(mut self, index: usize, value: V) -> Result<Self, ArrayError> {
        if index >= self.elements.len() {
            return Err(ArrayError::MissingBufferElement { index });
        }
        Arc::make_mut(&mut self.elements)[index] = value;
        Ok(self)
    }
}
