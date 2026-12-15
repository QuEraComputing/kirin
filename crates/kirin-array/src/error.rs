use thiserror::Error;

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
    #[error("snapshot element type {actual} does not match reference element type {expected}")]
    SnapshotElementType { expected: String, actual: String },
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
    #[error("expected zero or one operand for a slice bound")]
    SliceBound,
    #[error("window of size {size} at {start} is out of bounds for extent {extent}")]
    Window {
        start: i64,
        size: usize,
        extent: usize,
    },
}

impl From<ArrayError> for kirin_interpreter::InterpreterError {
    fn from(_: ArrayError) -> Self {
        Self::Custom("invalid array operation")
    }
}
