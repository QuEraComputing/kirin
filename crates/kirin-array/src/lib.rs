//! Immutable ranked arrays, structural operations, and mutable array references.
//!
//! A language supplies the element type; indices, extents, and the results of
//! `array.rank`/`array.dim`/`array.len` are `i64`. Row-major dense arrays are
//! always available as constant payloads and share their contents with
//! immutable snapshots. The default `cpu` feature adds references, typed
//! storage, and forward execution.

mod dense;
mod error;
pub mod interpreter;
mod ops;
#[cfg(feature = "cpu")]
mod reference;
mod ty;

pub use dense::DenseArray;
pub use error::ArrayError;
pub use ops::{Array, ArrayRefOps};
#[cfg(feature = "cpu")]
pub use reference::ArrayRef;
pub use ty::{ArrayRefType, ArrayType, HasArrayType};
