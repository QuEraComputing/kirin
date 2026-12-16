//! Immutable ranked arrays, structural operations, and mutable array references.
//!
//! A language supplies the element type; indices, extents, and the results of
//! `array.rank`/`array.dim`/`array.len` are `i64`. The default `cpu` feature
//! provides row-major dense arrays, references, and forward execution; dense
//! arrays share their contents with immutable snapshots.

#[cfg(feature = "cpu")]
mod dense;
mod error;
pub mod interpreter;
mod ops;
#[cfg(feature = "cpu")]
mod reference;
mod ty;

#[cfg(feature = "cpu")]
pub use dense::DenseArray;
pub use error::ArrayError;
pub use ops::Array;
#[cfg(feature = "cpu")]
pub use reference::ArrayRef;
pub use ty::{ArrayRefType, ArrayType, HasArrayType};
