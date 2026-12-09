//! Strong (true) liveness for Kirin: *which SSA values are transitively
//! needed by a root?*
//!
//! This crate is the sparse backward demand analysis: one [`Demand`] bit per
//! SSA value in each reached callable context, computed by [`DemandAnalysis`],
//! the shared sparse backward engine
//! ([`kirin_interpreter::SparseBackwardInterpreter`]) at the [`Demand`]
//! lattice.
//! Roots are the requested outputs of the analyzed callable, control roots
//! (branch conditions, loop bounds), and impure ordinary statements. Demand
//! crosses supported calls: a demanded call result requests the matching
//! callee output, and only the callee parameters that output needs demand
//! their call arguments. An ignored call demands nothing — this analysis
//! tracks demandedness, not side effects, so its results alone do not license
//! deleting effectful calls. A dead pure statement demands nothing.
//! Transfer comes from each dialect's `Interpretable<I, StrongDemand>` rule —
//! there is no structural fallback.
//!
//! ```ignore
//! let analyzed = DemandAnalysis::<Stage>::new(&program).analyze(stage, callee, [Demand::Live])?;
//! assert_eq!(analyzed.fact(analyzed.root(), some_value), Some(&Demand::Live));
//! ```

mod summary;
mod value;

pub use summary::DemandSummaryKey;
pub use value::Demand;

use kirin_interpreter::{InterpreterError, SameStageLinker, SparseBackwardInterpreter};
use summary::OutputDemandAnalysis;

/// Strong liveness over the [`Demand`] lattice.
///
/// Each resolved callee gets a summary per distinct output request, up to 64
/// requests. New requests beyond that budget merge into a shared summary.
pub type DemandAnalysis<'ir, S, E = InterpreterError, Lk = SameStageLinker> =
    SparseBackwardInterpreter<'ir, S, Demand, E, OutputDemandAnalysis, Lk>;
