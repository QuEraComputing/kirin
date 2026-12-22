//! Restricted in-place mutation layer over finalized IR.
//!
//! First slice of the rewrite engine described in
//! `docs/design/rewrite-engine.md`, in two layers:
//!
//! - [`Rewriter`] is the mutation entry point, with its
//!   [`MutationEvent`]/[`RewriteError`] vocabulary. It checks each edit's own
//!   preconditions and keeps every derived mirror (e.g. uses, predecessors)
//!   in step, one edit at a time.
//! - [`Program::run_pass`](crate::Program::run_pass) is the boundary around a
//!   whole pass. It takes the stage out of its program slot, lends a
//!   `Rewriter` to the pass, and verifies the derived metadata before putting
//!   the stage back. Any failure, such as an error, a panic, or a stale mirror,
//!   poisons the slot with a [`Quarantined`] stage instead, holding the mutated
//!   IR for diagnosis but not for further use.
//!
//! [`walk`] holds the traversal orders a rewrite driver visits statements in.
//!
//! See the [`rewriter`] module docs for what a single edit does and does not
//! guarantee, and [`pass`] for the boundary's failure routes.

mod bodies;
pub(crate) mod cfg;
mod clone;
pub(crate) mod digraph;
mod insert;
#[cfg(test)]
mod insert_tests;
mod list;
mod moves;
pub(crate) mod pass;
#[cfg(test)]
mod pass_tests;
pub(crate) mod quarantine;
mod results;
mod retype;
pub(crate) mod rewriter;
mod tracking;
pub(crate) mod ungraph;
pub mod walk;

pub use clone::IRMap;
pub use insert::InsertionPoint;
pub use quarantine::{QuarantineCause, Quarantined};
pub use rewriter::{MutationEvent, RewriteError, Rewriter};
pub use tracking::{MutationLog, MutationSink, NoEvents};

/// The borrow-only core of a pass, for whoever owns the stage — today
/// [`Program::run_pass`](crate::Program::run_pass), which owns a stage
/// container rather than bare stage info.
pub(crate) use pass::drive_pass;
