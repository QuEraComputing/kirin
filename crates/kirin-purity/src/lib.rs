//! Interprocedural proof of strong purity for dead-code elimination.
//!
//! A pure callable terminates and has no observable behavior except through
//! its SSA results. Run on valid IR with the same linker and execution
//! semantics that the optimization must preserve.
//!
//! Implement [`PurityOp`] on each stage language, delegating to the provided
//! rules for wrapped function and control-flow dialects. The default rule
//! trusts [`kirin_ir::IsPure`]. Supply a stricter rule for any operation that
//! can trap, diverge, or observe hidden state under your execution semantics.

mod analysis;
mod rules;
mod scan;

pub use analysis::{Purity, PurityAnalysis, PurityStage};
pub use rules::{PurityOp, PurityRule};
