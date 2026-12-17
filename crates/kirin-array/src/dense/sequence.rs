use crate::{ArrayError, DenseArray};

impl<V: Clone> DenseArray<V> {
    pub fn splice(&self, start: i64, stop: i64, replacement: &Self) -> Result<Self, ArrayError> {
        let extent = self.len()?;
        let replacement_extent = replacement.len()?;
        let clip = |index| Self::signed_position(index, extent).clamp(0, extent as i128) as usize;
        let start = clip(start);
        let stop = clip(stop).max(start);
        let count = (extent - (stop - start))
            .checked_add(replacement_extent)
            .ok_or(ArrayError::Size)?;
        let mut elements = Self::reserve(count)?;
        elements.extend_from_slice(&self.elements()[..start]);
        elements.extend_from_slice(replacement.elements());
        elements.extend_from_slice(&self.elements()[stop..]);
        Self::new([count], elements)
    }

    pub fn set_slice(
        &self,
        start: Option<i64>,
        stop: Option<i64>,
        step: i64,
        replacement: &Self,
    ) -> Result<Self, ArrayError> {
        let extent = self.len()?;
        let actual = replacement.len()?;
        let positions = Self::slice_positions(extent, start, stop, step)?;
        if step == 1 {
            let start = start.unwrap_or(0);
            let end = stop.map_or(extent as i128, i128::from);
            let end = i64::try_from(end).map_err(|_| ArrayError::Size)?;
            return self.splice(start, end, replacement);
        }
        let expected = positions.len();
        if expected != actual {
            return Err(ArrayError::ElementCount { expected, actual });
        }
        let mut elements = Self::reserve(extent)?;
        elements.extend_from_slice(self.elements());
        for (position, value) in positions.zip(replacement.elements()) {
            elements[position] = value.clone();
        }
        Self::new([extent], elements)
    }

    pub fn delete_slice(
        &self,
        start: Option<i64>,
        stop: Option<i64>,
        step: i64,
    ) -> Result<Self, ArrayError> {
        let positions = Self::slice_positions(self.len()?, start, stop, step)?;
        let count = self.elements().len() - positions.len();
        let mut elements = Self::reserve(count)?;
        let mut positions = positions;
        let mut next_removed = if step > 0 {
            positions.next()
        } else {
            positions.next_back()
        };
        for (index, element) in self.elements().iter().enumerate() {
            if next_removed == Some(index) {
                next_removed = if step > 0 {
                    positions.next()
                } else {
                    positions.next_back()
                };
            } else {
                elements.push(element.clone());
            }
        }
        Self::new([count], elements)
    }

    pub fn concat(&self, other: &Self) -> Result<Self, ArrayError> {
        let count = self
            .len()?
            .checked_add(other.len()?)
            .ok_or(ArrayError::Size)?;
        let mut elements = Self::reserve(count)?;
        elements.extend_from_slice(self.elements());
        elements.extend_from_slice(other.elements());
        Self::new([count], elements)
    }

    pub fn repeat(&self, count: i64) -> Result<Self, ArrayError> {
        let len = self.len()?;
        let count = if count > 0 && len != 0 {
            usize::try_from(count).map_err(|_| ArrayError::Size)?
        } else {
            0
        };
        let extent = len.checked_mul(count).ok_or(ArrayError::Size)?;
        let mut elements = Self::reserve(extent)?;
        for _ in 0..count {
            elements.extend_from_slice(self.elements());
        }
        Self::new([extent], elements)
    }
}

impl<V> DenseArray<V> {
    /// Length of a rank-one sequence.
    pub fn len(&self) -> Result<usize, ArrayError> {
        self.require_rank(1)?;
        Ok(self.shape()[0])
    }

    pub fn is_empty(&self) -> Result<bool, ArrayError> {
        Ok(self.len()? == 0)
    }
}
