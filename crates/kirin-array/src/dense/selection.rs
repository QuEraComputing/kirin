use crate::{ArrayError, DenseArray};

impl<V: Clone> DenseArray<V> {
    pub fn slice(
        &self,
        axis: i64,
        start: Option<i64>,
        stop: Option<i64>,
        step: i64,
    ) -> Result<Self, ArrayError> {
        let axis = self.axis(axis)?;
        let extent = self.shape()[axis];
        let positions = Self::slice_positions(extent, start, stop, step)?;
        self.select_axis(axis, positions.len(), positions)
    }

    pub(super) fn slice_positions(
        extent: usize,
        start: Option<i64>,
        stop: Option<i64>,
        step: i64,
    ) -> Result<impl ExactSizeIterator<Item = usize> + DoubleEndedIterator + Clone, ArrayError>
    {
        if step == 0 {
            return Err(ArrayError::ZeroStep);
        }

        let (min, max, first, last) = if step > 0 {
            (0, extent as i128, 0, extent as i128)
        } else {
            (-1, extent as i128 - 1, extent as i128 - 1, -1)
        };
        let bound = |bound: Option<i64>, default| {
            bound.map_or(default, |value| {
                Self::signed_position(value, extent).clamp(min, max)
            })
        };
        let start = bound(start, first);
        let stop = bound(stop, last);
        let step = i128::from(step);
        let distance = (stop - start) * step.signum();
        let count = if distance > 0 {
            (1 + (distance - 1) / step.abs()) as usize
        } else {
            0
        };
        Ok((0..count).map(move |i| (start + i as i128 * step) as usize))
    }

    pub fn window(&self, axis: i64, start: i64, size: usize) -> Result<Self, ArrayError> {
        let axis = self.axis(axis)?;
        let extent = self.shape()[axis];
        let position = Self::signed_position(start, extent);
        if position < 0 || position + size as i128 > extent as i128 {
            return Err(ArrayError::Window {
                start,
                size,
                extent,
            });
        }
        let start = position as usize;
        self.select_axis(axis, size, start..start + size)
    }

    pub fn take(&self, axis: i64, indices: &[i64]) -> Result<Self, ArrayError> {
        let axis = self.axis(axis)?;
        let extent = self.shape()[axis];
        let positions = indices
            .iter()
            .map(|&index| Self::checked_index(index, extent))
            .collect::<Result<Vec<_>, _>>()?;
        self.select_axis(axis, positions.len(), positions.iter().copied())
    }

    fn select_axis(
        &self,
        axis: usize,
        extent: usize,
        positions: impl Iterator<Item = usize> + Clone,
    ) -> Result<Self, ArrayError> {
        let mut shape = self.shape().to_vec();
        shape[axis] = extent;
        let count = Self::element_count(&shape)?;
        let mut elements = Self::reserve(count)?;
        if count != 0 {
            let stride = Self::element_count(&shape[axis + 1..])?;
            for block in self.elements().chunks_exact(self.shape()[axis] * stride) {
                for position in positions.clone() {
                    let start = position * stride;
                    elements.extend_from_slice(&block[start..start + stride]);
                }
            }
        }
        Self::new(shape, elements)
    }
}
