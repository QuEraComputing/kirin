//! Value-domain integration for the array dialect.
//!
//! The CPU `ForwardEval` rule is concrete-only: it needs dense buffers,
//! concrete indices, and references whose contents change in place, none of
//! which a lattice value provides. An abstract domain implements [`ArrayEval`]
//! itself, as constant propagation does with unknown results. No abstract
//! domain implements [`ArrayRefEval`] yet, so constant propagation cannot analyze
//! languages with [`ArrayRefOps`](crate::ArrayRefOps). Strong demand and classic
//! liveness support both dialects.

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
