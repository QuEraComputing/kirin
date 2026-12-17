//! Emission of a parsed statement and everything nested in it.

mod bodies;
mod driver;
mod frames;

pub use bodies::{Bodies, Body, OpenBody};
pub(crate) use driver::emit_parsed;
