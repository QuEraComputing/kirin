//! Value-domain integration for the array dialect.

mod backward;
mod eval;
#[cfg(feature = "cpu")]
mod forward;
#[cfg(feature = "cpu")]
mod layout;
#[cfg(feature = "cpu")]
mod value;

pub use eval::ArrayEval;
#[cfg(feature = "cpu")]
pub use value::{ArrayRefValue, ArrayValue};
