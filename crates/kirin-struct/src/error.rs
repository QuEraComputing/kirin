use thiserror::Error;

/// Errors in a record schema or operation.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum StructError {
    #[error("duplicate struct field {0:?}")]
    DuplicateField(String),
    #[error("expected {expected} struct fields, got {actual}")]
    Arity { expected: usize, actual: usize },
    #[error("struct field {field:?} does not match its declared type")]
    FieldType { field: String },
    #[error("struct.new requires a struct result type")]
    ExpectedStructType,
    #[error("struct.get requires a struct value")]
    ExpectedStructValue,
    #[error("unknown struct field {0:?}")]
    UnknownField(String),
}

impl From<StructError> for kirin_interpreter::InterpreterError {
    fn from(error: StructError) -> Self {
        Self::Custom(match error {
            StructError::DuplicateField(_) => "duplicate struct field",
            StructError::Arity { .. } => "invalid struct field count",
            StructError::FieldType { .. } => "invalid struct field type",
            StructError::ExpectedStructType => "struct.new requires a struct result type",
            StructError::ExpectedStructValue => "struct.get requires a struct value",
            StructError::UnknownField(_) => "unknown struct field",
        })
    }
}
