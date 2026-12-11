//! The analysis database for Kirin passes.
//!
//! A pass reads analysis results, such as constant propagation, through a
//! [`Database`]: it owns the program, caches each analysis's result per key,
//! computes the results a pass requires before the pass starts, and drops
//! every cached result once a pass edits the IR.
#![forbid(unsafe_code)]

mod cache;
mod database;
mod error;
mod kind;
mod requirement;

pub use cache::AnalysisCache;
pub use database::Database;
pub use error::{AnalysisError, RunPassError};
pub use kind::{Analysis, AnalysisKind};
pub use requirement::Requirement;
