//! Interpreters and analyses for the toy language.
//!
//! All execution machinery lives in `kirin-interpreter`; this module only
//! picks value types, error lifting, and linkers. The cross-language behavior
//! (source-stage functions calling lowered-stage-only functions and back) is
//! a linker choice: [`CrossStageLinker`].

mod error;
mod frame;

#[cfg(test)]
mod multi_return_tests;
#[cfg(test)]
mod tests;

pub use error::ToyError;
pub use frame::ToyAbstractFrame;
pub(crate) use frame::ToyDenseBackwardFrame;
use frame::ToyFrame;

use std::hash::Hash;

use kirin::prelude::{CFG, CompileStage, GetInfo, Program, SSAValue};
use kirin_constprop::{ConstPropAnalysis, ConstPropValue};
use kirin_demand::{Demand, DemandAnalysis, DemandSummaryKey};
use kirin_interpreter::engine::{
    AnalysisResults, ConcreteInterpreterCore, CrossStageLinker, LinkTarget, Linker,
    SameStageLinker, SparseForwardInterpreter, expect_single,
};
use kirin_interpreter::{
    Body, Callee, ClassicLiveness, InterpDispatch, InterpreterError, ProgramPoint,
    SparseForwardTransfer, StrongDemand,
};
use kirin_liveness::{DenseLiveness, LiveSet};
use kirin_scf::ForLoopValue;

use crate::stage::Stage;

type ToyEngine<'ir, Lk> =
    ConcreteInterpreterCore<'ir, Stage, i64, ToyError, Lk, ToyFrame<i64, ToyError>>;

/// Concrete toy-language interpreter. Its explicitly declared frame-stack-item enum
/// includes the dialect-owned SCF continuations but remains private behind
/// this wrapper.
pub struct ToyInterpreter<'ir, Lk = CrossStageLinker> {
    inner: ToyEngine<'ir, Lk>,
}

impl<'ir> ToyInterpreter<'ir, CrossStageLinker> {
    pub fn new(program: &'ir Program<Stage>) -> Self {
        Self {
            inner: ConcreteInterpreterCore::new(program).with_linker(CrossStageLinker),
        }
    }
}

impl<'ir> ToyInterpreter<'ir, SameStageLinker> {
    fn same_stage(program: &'ir Program<Stage>) -> Self {
        Self {
            inner: ConcreteInterpreterCore::new(program),
        }
    }
}

impl<'ir, Lk> ToyInterpreter<'ir, Lk>
where
    Lk: Linker<Stage>,
{
    pub fn call_by_name(
        &mut self,
        stage_name: &str,
        function_name: &str,
        args: impl IntoIterator<Item = i64>,
    ) -> Result<kirin::prelude::Product<i64>, ToyError> {
        self.inner.call_by_name(stage_name, function_name, args)
    }
}

/// Cross-language constant propagation, with a frame type embedding the SCF
/// loop frame.
pub type ToyConstProp<'ir, C, Lk = CrossStageLinker> = SparseForwardInterpreter<
    'ir,
    Stage,
    ConstPropValue<C>,
    ToyError,
    ConstPropAnalysis<C>,
    Lk,
    ToyAbstractFrame<ConstPropValue<C>, ToyError>,
>;

/// Classic per-point liveness over toy's private dense stack item: the reverse
/// block walk plus the SCF dense continuations. Defaults to [`SameStageLinker`]:
/// unlike execution and constprop, liveness is pinned to the stage it is asked
/// for.
pub(crate) type ToyDenseLiveness<'ir, Lk = SameStageLinker> = DenseLiveness<
    'ir,
    Stage,
    InterpreterError,
    ToyDenseBackwardFrame<LiveSet, InterpreterError>,
    Lk,
>;

/// What [`ToyDenseLiveness`] returns: the live set at each program point of
/// the one analyzed callable.
pub(crate) type ToyLiveness = AnalysisResults<LinkTarget, ProgramPoint, LiveSet, ClassicLiveness>;

/// Execute `function_name` starting at `stage_name`, following calls across
/// language boundaries.
pub fn run_i64(
    program: &Program<Stage>,
    stage_name: &str,
    function_name: &str,
    args: &[i64],
) -> Result<i64, ToyError> {
    let mut interp = ToyInterpreter::new(program);
    expect_single(interp.call_by_name(stage_name, function_name, args.iter().copied())?)
}

/// Execute within the source stage only.
pub fn run_source_i64(
    program: &Program<Stage>,
    function_name: &str,
    args: &[i64],
) -> Result<i64, ToyError> {
    run_same_stage_i64(program, "source", function_name, args)
}

/// Execute within the lowered stage only.
pub fn run_lowered_i64(
    program: &Program<Stage>,
    function_name: &str,
    args: &[i64],
) -> Result<i64, ToyError> {
    run_same_stage_i64(program, "lowered", function_name, args)
}

fn run_same_stage_i64(
    program: &Program<Stage>,
    stage_name: &str,
    function_name: &str,
    args: &[i64],
) -> Result<i64, ToyError> {
    let mut interp = ToyInterpreter::same_stage(program);
    expect_single(interp.call_by_name(stage_name, function_name, args.iter().copied())?)
}

/// Run constant propagation from `function_name` at `stage_name`, following
/// calls across language boundaries. Returns the function's inferred return
/// value at the fixpoint.
pub fn analyze_constprop<'ir, C>(
    program: &'ir Program<Stage>,
    stage_name: &str,
    function_name: &str,
    args: &[ConstPropValue<C>],
) -> Result<ConstPropValue<C>, ToyError>
where
    C: Clone + Eq + Hash + ForLoopValue,
    Stage: InterpDispatch<
        SparseForwardTransfer<
            'ir,
            Stage,
            ConstPropValue<C>,
            ToyError,
            ConstPropAnalysis<C>,
            CrossStageLinker,
            ToyAbstractFrame<ConstPropValue<C>, ToyError>,
        >,
    >,
{
    let analysis: ToyConstProp<'_, C> = ToyConstProp::new(program).with_linker(CrossStageLinker);
    let analyzed = analysis.analyze_by_name(stage_name, function_name, args.iter().cloned())?;
    // A function that never returns has no response: no value to report.
    expect_single(analyzed.response(analyzed.root()).unwrap_or_default())
}

/// Run classic per-point liveness (dense backward — regalloc-grade
/// block-boundary and per-statement sets) over `function_name`'s body at
/// `stage_name`. Consumes the finalized IR directly; strong demand
/// ([`analyze_demand`]) is an independent analysis and is not involved.
///
/// Stage-pinned: a `function_name` with no live specialization at `stage_name`
/// is an error, not a cue to analyze some other stage's body.
pub fn analyze_classic_liveness(
    program: &Program<Stage>,
    stage_name: &str,
    function_name: &str,
) -> Result<(CompileStage, CFG, ToyLiveness), InterpreterError> {
    let analysis: ToyDenseLiveness<'_> = ToyDenseLiveness::<_>::new(program);
    let analyzed = analysis.analyze_by_name(stage_name, function_name)?;
    let root = *analyzed.root();
    let Body::CFG(cfg) = root.body(program)? else {
        return Err(InterpreterError::Custom(
            "classic liveness target is not a CFG function",
        ));
    };
    Ok((root.stage, cfg, analyzed))
}

/// Run strong liveness (sparse backward demand) over `function_name`'s body
/// at `stage_name`. Independent of [`analyze_classic_liveness`], and
/// stage-pinned in the same way.
pub fn analyze_demand(
    program: &Program<Stage>,
    stage_name: &str,
    function_name: &str,
) -> Result<AnalysisResults<DemandSummaryKey, SSAValue, Demand, StrongDemand>, InterpreterError> {
    let stage = program
        .stage_by_name(stage_name)
        .ok_or_else(|| InterpreterError::MissingStageName(stage_name.into()))?;
    let function = program
        .lookup_function_by_name(function_name)
        .ok_or_else(|| InterpreterError::MissingFunctionName(function_name.into()))?;
    let root = SameStageLinker
        .resolve(program, stage, &Callee::Function(function))?
        .specialization;
    let returns = match program
        .stage(stage)
        .ok_or(InterpreterError::MissingStage(stage))?
    {
        Stage::Source(info) => root.get_info(info).and_then(|f| f.return_types(info)),
        Stage::Lowered(info) => root.get_info(info).and_then(|f| f.return_types(info)),
    }
    .ok_or(InterpreterError::Custom("demand root has no signature"))?;
    DemandAnalysis::<_>::new(program).analyze(
        stage,
        Callee::Specialized(root),
        std::iter::repeat_n(Demand::Live, returns.len()),
    )
}
