use thiserror::Error;

/// An error raised by array values and the array interpreter rules.
///
/// The `Display` message carries the offending index, extent, axis, or count.
/// The conversion into [`kirin_interpreter::InterpreterError`] is lossy: that
/// error holds only a static message, so the payload is dropped. A language
/// that wants detailed messages should use an error type that wraps
/// `ArrayError`, for example a `thiserror` enum with
/// `#[error(transparent)] Array(#[from] ArrayError)`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ArrayError {
    #[error("expected an array value")]
    ExpectedArray,
    #[error("expected an array reference")]
    ExpectedArrayRef,
    #[error("expected an array result type")]
    ExpectedArrayType,
    #[error("array.from_elements requires a statically shaped result type")]
    ExpectedStaticShape,
    #[error("result shape requires {expected} dynamic extents, got {actual}")]
    DynamicExtentCount { expected: usize, actual: usize },
    #[error("expected an array reference type for the new reference result")]
    ExpectedArrayRefType,
    #[error("array reference storage is poisoned")]
    RefPoisoned,
    #[error("axis {axis} expects extent {expected}, got {actual}")]
    StaticExtent {
        axis: usize,
        expected: usize,
        actual: usize,
    },
    #[error("array element at flat index {index} does not match type {expected}")]
    ElementType { index: usize, expected: String },
    #[error("expected an integer index")]
    ExpectedIndex,
    #[error("expected a non-negative extent, got {0}")]
    InvalidExtent(i64),
    #[error("axis {axis} is out of bounds for rank {rank}")]
    Axis { axis: i64, rank: usize },
    #[error("expected rank {expected}, got {actual}")]
    Rank { expected: usize, actual: usize },
    #[error("index {index} is out of bounds for extent {extent}")]
    Index { index: i64, extent: usize },
    #[error("array shape expects {expected} elements, got {actual}")]
    ElementCount { expected: usize, actual: usize },
    #[error("element type {element} is not supported by this storage factory")]
    UnsupportedElementType { element: String },
    #[error("array buffer has no element at flat index {index}")]
    MissingBufferElement { index: usize },
    #[error("array size does not fit in memory")]
    Size,
    #[error("slice step must be nonzero")]
    ZeroStep,
    #[error("window of size {size} at {start} is out of bounds for extent {extent}")]
    Window {
        start: i64,
        size: usize,
        extent: usize,
    },
}

/// Lossy: keeps a static description of the variant and drops its payload.
/// Wrap [`ArrayError`] in a language error type to keep the full message.
impl From<ArrayError> for kirin_interpreter::InterpreterError {
    fn from(error: ArrayError) -> Self {
        Self::Custom(match error {
            ArrayError::ExpectedArray => "expected an array value",
            ArrayError::ExpectedArrayRef => "expected an array reference",
            ArrayError::ExpectedArrayType => "expected an array result type",
            ArrayError::ExpectedStaticShape => {
                "array.from_elements requires a statically shaped result type"
            }
            ArrayError::DynamicExtentCount { .. } => {
                "dynamic extent count does not match the result shape"
            }
            ArrayError::ExpectedArrayRefType => {
                "expected an array reference type for the new reference result"
            }
            ArrayError::RefPoisoned => "array reference storage is poisoned",
            ArrayError::StaticExtent { .. } => "array extent does not match a static extent",
            ArrayError::ElementType { .. } => "array element does not match the element type",
            ArrayError::ExpectedIndex => "expected an integer index",
            ArrayError::InvalidExtent(_) => "expected a non-negative extent",
            ArrayError::Axis { .. } => "array axis is out of bounds",
            ArrayError::Rank { .. } => "array rank mismatch",
            ArrayError::Index { .. } => "array index is out of bounds",
            ArrayError::ElementCount { .. } => "array shape does not match the element count",
            ArrayError::UnsupportedElementType { .. } => {
                "element type is not supported by this storage factory"
            }
            ArrayError::MissingBufferElement { .. } => "array buffer is missing an element",
            ArrayError::Size => "array size does not fit in memory",
            ArrayError::ZeroStep => "slice step must be nonzero",
            ArrayError::Window { .. } => "array window is out of bounds",
        })
    }
}

#[cfg(test)]
mod tests {
    use kirin_interpreter::InterpreterError;

    use super::ArrayError;

    #[test]
    fn interpreter_error_keeps_the_array_diagnostic_kind() {
        let zero_step = InterpreterError::from(ArrayError::ZeroStep);
        let index = InterpreterError::from(ArrayError::Index {
            index: 3,
            extent: 2,
        });
        assert_eq!(
            zero_step,
            InterpreterError::Custom("slice step must be nonzero")
        );
        assert_eq!(
            index,
            InterpreterError::Custom("array index is out of bounds")
        );
    }
}
