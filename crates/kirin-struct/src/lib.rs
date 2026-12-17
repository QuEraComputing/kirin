//! Immutable records with ordered, named fields.
//!
//! The name and ordered field schema identify a record type. The schema is
//! written inline in a type annotation, for example `struct<Point, [x: i64, y: i64]>`.
//! An embedding language chooses its field type domain and how to represent
//! records in its interpreter value domain by implementing [`RecordRepr`] and
//! [`StructDomain`].

#[cfg(feature = "array")]
pub mod array;
mod error;
mod interpreter;
mod record_type;
mod value;

pub use error::StructError;
pub use interpreter::{RecordRepr, StructDomain, StructView};
pub use record_type::{StructField, StructType};
pub use value::StructValue;

use kirin::prelude::*;

/// Constructs a record or extracts a field by name.
///
/// Both operations are pure data movement: under demand analysis their
/// operands are needed only when their result is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(pure, builders, type = T)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Struct<T: CompileTimeValue + PrettyPrint> {
    /// Constructs a value from operands in schema order.
    #[chumsky(format = "$new [[{fields}]] -> {ty}")]
    New {
        fields: Vec<SSAValue>,
        #[kirin(type = ty.clone())]
        result: ResultValue,
        ty: T,
    },
    /// Extracts a field by its name.
    #[chumsky(format = "$get {source}, {field} -> {result:type}")]
    Get {
        source: SSAValue,
        field: String,
        result: ResultValue,
    },
}
