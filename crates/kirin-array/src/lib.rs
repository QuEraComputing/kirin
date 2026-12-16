//! Immutable ranked arrays, structural operations, and mutable array references.
//!
//! A language supplies the element type; indices, extents, and the results of
//! `array.rank`/`array.dim`/`array.len` are `i64`. Dense arrays use row-major
//! order and share their contents with immutable snapshots.

mod dense;
mod error;
pub mod interpreter;
mod ops;
mod reference;
mod ty;

pub use dense::DenseArray;
pub use error::ArrayError;
pub use ops::Array;
pub use reference::ArrayRef;
pub use ty::{ArrayRefType, ArrayType, HasArrayType};
