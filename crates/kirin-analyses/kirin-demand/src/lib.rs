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
//! there is no structural fallback. The one exception is a callable with an
//! `UnGraph` body: an undirected graph says nothing about which way values
//! flow, so everything in it is demanded and no rule runs there.
//!
//! [`StageDemand`] analyzes a whole stage: every live specialization is a
//! root, with everything it returns demanded.
//!
//! ```ignore
//! let analyzed = DemandAnalysis::<Stage>::new(&program).analyze(stage, callee, [Demand::Live])?;
//! assert_eq!(analyzed.fact(analyzed.root(), some_value), Some(&Demand::Live));
//! ```

mod stage;
mod summary;
mod value;

pub use stage::{DemandedValues, StageDemand};
pub use summary::{DemandSummaryKey, OutputDemandAnalysis};
pub use value::Demand;

use kirin_interpreter::{InterpreterError, SameStageLinker, SparseBackwardInterpreter};

/// Strong liveness over the [`Demand`] lattice.
///
/// Each resolved callee gets a summary per distinct output request, up to 64
/// requests by default. New requests beyond that budget merge into a shared
/// summary. To set the limit, pass [`OutputDemandAnalysis::with_budget`] to
/// [`Self::new_with_analysis`].
pub type DemandAnalysis<'ir, S, E = InterpreterError, Lk = SameStageLinker> =
    SparseBackwardInterpreter<'ir, S, Demand, E, OutputDemandAnalysis, Lk>;
