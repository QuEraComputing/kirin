//! IR types and operations for immutable ranked arrays and mutable array references.

mod interpreter;
mod ops;
mod ty;

pub use ops::Array;
pub use ty::{ArrayRefType, ArrayType};
