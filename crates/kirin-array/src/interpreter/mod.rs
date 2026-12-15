//! Value-domain integration for the array dialect.

mod backward;
#[cfg(feature = "cpu")]
mod buffer;
mod eval;
#[cfg(feature = "cpu")]
mod forward;
#[cfg(feature = "cpu")]
mod layout;
#[cfg(feature = "cpu")]
mod value;

#[cfg(feature = "cpu")]
pub use buffer::{ArrayBuffer, ArrayFactory, ArrayStorage};
pub use eval::ArrayEval;
#[cfg(feature = "cpu")]
pub use value::{ArrayRefValue, ArrayValue};
