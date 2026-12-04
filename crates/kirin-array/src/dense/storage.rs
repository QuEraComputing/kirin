use ndarray::{ArcArray, ArrayD, IxDyn};

use crate::ArrayError;

/// An immutable CPU array with contiguous, row-major storage.
/// Clones share the backing elements, and updates preserve earlier snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DenseArray<V> {
    data: ArcArray<V, IxDyn>,
}

impl<V> DenseArray<V> {
    pub fn new(shape: impl Into<Box<[usize]>>, elements: Vec<V>) -> Result<Self, ArrayError> {
        let shape = shape.into();
        Self::validate_element_count(&shape, elements.len())?;
        let data = ArrayD::from_shape_vec(IxDyn(&shape), elements).map_err(|_| ArrayError::Size)?;
        Ok(Self { data: data.into() })
    }

    /// Change the shape while retaining the same shared element buffer.
    pub fn reshape(self, shape: impl Into<Box<[usize]>>) -> Result<Self, ArrayError> {
        let shape = shape.into();
        Self::validate_element_count(&shape, self.data.len())?;
        let data = self
            .data
            .into_shape_with_order(IxDyn(&shape))
            .map_err(|_| ArrayError::Size)?;
        Ok(Self { data })
    }

    pub fn shape(&self) -> &[usize] {
        self.data.shape()
    }

    pub fn elements(&self) -> &[V] {
        self.data.as_slice().expect("dense arrays are row-major")
    }

    pub fn rank(&self) -> usize {
        self.data.ndim()
    }

    pub fn dim(&self, axis: i64) -> Result<usize, ArrayError> {
        Ok(self.shape()[self.axis(axis)?])
    }

    pub fn extract(&self, indices: &[i64]) -> Result<&V, ArrayError> {
        Ok(&self.elements()[self.offset(indices)?])
    }

    pub(super) fn element_count(shape: &[usize]) -> Result<usize, ArrayError> {
        if shape.contains(&0) {
            return Ok(0);
        }
        shape.iter().try_fold(1usize, |count, &extent| {
            count.checked_mul(extent).ok_or(ArrayError::Size)
        })
    }

    fn validate_element_count(shape: &[usize], actual: usize) -> Result<(), ArrayError> {
        let expected = Self::element_count(shape)?;
        if expected != actual {
            return Err(ArrayError::ElementCount { expected, actual });
        }
        Ok(())
    }

    pub(super) fn reserve(count: usize) -> Result<Vec<V>, ArrayError> {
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
        Self::checked_index(axis, self.rank()).map_err(|_| ArrayError::Axis {
            axis,
            rank: self.rank(),
        })
    }

    fn offset(&self, indices: &[i64]) -> Result<usize, ArrayError> {
        self.require_rank(indices.len())?;
        // Validate every coordinate before doing stride arithmetic. An empty
        // axis makes every coordinate invalid even if other axes are huge.
        for (&index, &extent) in indices.iter().zip(self.shape()) {
            Self::checked_index(index, extent)?;
        }
        Ok(indices
            .iter()
            .zip(self.shape())
            .fold(0, |offset, (&index, &extent)| {
                offset * extent + Self::signed_position(index, extent) as usize
            }))
    }
}

impl<V: Clone> DenseArray<V> {
    pub fn set(mut self, indices: &[i64], value: V) -> Result<Self, ArrayError> {
        let offset = self.offset(indices)?;
        self.data
            .as_slice_mut()
            .expect("dense arrays are row-major")[offset] = value;
        Ok(self)
    }
}
