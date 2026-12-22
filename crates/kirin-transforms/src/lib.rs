//! Transformation passes over Kirin IR.
//!
//! A pass implements [`Pass`]: it names the analyses it reads, and the
//! analysis [`Database`](kirin_database::Database) computes them before the
//! pass edits its stage.

mod dce;
mod pass;

pub use dce::DeadCodeElimination;
pub use pass::Pass;
