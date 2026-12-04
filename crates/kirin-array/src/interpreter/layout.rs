use std::fmt;

use crate::{ArrayError, ArrayType, DenseArray};

impl<T: fmt::Display> ArrayType<T> {
    fn resolve_shape(&self, dynamic_extents: &[usize]) -> Result<Vec<usize>, ArrayError> {
        let mut dynamic = dynamic_extents.iter().copied();
        let shape = self
            .shape()
            .iter()
            .map(|extent| extent.or_else(|| dynamic.next()))
            .collect::<Option<Vec<_>>>();
        if let Some(shape) = shape
            && dynamic.next().is_none()
        {
            return Ok(shape);
        }
        Err(ArrayError::DynamicExtentCount {
            expected: self
                .shape()
                .iter()
                .filter(|extent| extent.is_none())
                .count(),
            actual: dynamic_extents.len(),
        })
    }

    pub(crate) fn array_from_elements<V>(
        &self,
        elements: Vec<V>,
        matches_element: impl Fn(&V, &T) -> bool,
    ) -> Result<DenseArray<V>, ArrayError> {
        let shape = self
            .shape()
            .iter()
            .copied()
            .collect::<Option<Vec<_>>>()
            .ok_or(ArrayError::ExpectedStaticShape)?;
        let array = DenseArray::new(shape, elements)?;
        self.validate_elements(array.elements(), matches_element)?;
        Ok(array)
    }

    pub(crate) fn reshape_array<V>(
        &self,
        array: DenseArray<V>,
        dynamic_extents: &[usize],
        matches_element: impl Fn(&V, &T) -> bool,
    ) -> Result<DenseArray<V>, ArrayError> {
        let array = array.reshape(self.resolve_shape(dynamic_extents)?)?;
        self.validate_elements(array.elements(), matches_element)?;
        Ok(array)
    }

    pub(crate) fn validate<V>(
        &self,
        array: &DenseArray<V>,
        matches_element: impl Fn(&V, &T) -> bool,
    ) -> Result<(), ArrayError> {
        self.validate_shape(array.shape())?;
        self.validate_elements(array.elements(), matches_element)
    }

    fn validate_elements<V>(
        &self,
        elements: &[V],
        matches_element: impl Fn(&V, &T) -> bool,
    ) -> Result<(), ArrayError> {
        if let Some(index) = elements
            .iter()
            .position(|value| !matches_element(value, self.element()))
        {
            return Err(ArrayError::ElementType {
                index,
                expected: self.element().to_string(),
            });
        }
        Ok(())
    }

    pub(crate) fn validate_shape(&self, shape: &[usize]) -> Result<(), ArrayError> {
        let expected = self.rank();
        let actual = shape.len();
        if expected != actual {
            return Err(ArrayError::Rank { expected, actual });
        }
        for (axis, (&expected, &actual)) in self.shape().iter().zip(shape).enumerate() {
            if let Some(expected) = expected
                && expected != actual
            {
                return Err(ArrayError::StaticExtent {
                    axis,
                    expected,
                    actual,
                });
            }
        }
        Ok(())
    }
}
