//! Value-domain integration for the array dialect.
//!
//! The `ForwardEval` rule is concrete-only: it needs dense buffers, concrete
//! indices, and references whose contents change in place, none of which a
//! lattice value provides. Abstract engines cannot run a language that
//! includes [`Array`](crate::Array) yet.

mod backward;
mod forward;
mod value;

pub use value::{ArrayRefValue, ArrayValue};
