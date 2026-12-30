//! Value-domain integration for the array dialect.
//!
//! The `ForwardEval` rule is concrete-only: it needs dense buffers, concrete
//! indices, and references whose contents change in place, none of which a
//! lattice value provides. Abstract engines cannot run a language that
//! includes [`Array`](crate::Array) yet.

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
pub use eval::{ArrayEval, ArrayRefEval};
#[cfg(feature = "cpu")]
pub use value::{ArrayRefValue, ArrayTypedValue, ArrayValue};
