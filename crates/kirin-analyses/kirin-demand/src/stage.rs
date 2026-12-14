use std::collections::HashSet;
use std::marker::PhantomData;

use kirin_database::{Analysis, AnalysisError, AnalysisKind, Database};
use kirin_function::inline::FunctionOps;
use kirin_interpreter::{
    Callee, InterpDispatch, InterpreterError, SameStageLinker, SparseBackwardTransfer, StageQuery,
    StrongDemand,
};
use kirin_ir::walk::{PreOrder, WalkOrder, WalkResult};
use kirin_ir::{
    Block, Body, CompileStage, Dialect, GetInfo, HasCallableBody, HasStageInfo, SSAValue,
    SpecializedFunctionInfo, StageInfo, StageMeta, Statement,
};

use crate::{Demand, DemandAnalysis, OutputDemandAnalysis};

/// Strong demand over a whole stage of language `L`: the values some function
/// of the stage needs to compute what it returns or the effects it has.
///
/// Every live specialization is a root, with every value it returns demanded,
/// so every function counts as an entry point. A value is demanded if any
/// root, or any function a root calls, demands it.
///
/// A call is analyzed only when one of its results is demanded, so an
/// argument of a call whose results are all unused is not demanded, even if
/// the callee has effects that read it.
///
/// It resolves calls with [`SameStageLinker`] and reports
/// [`InterpreterError`], so a language whose calls cross stages cannot use it.
pub struct StageDemand<L>(PhantomData<fn() -> L>);

/// The values of one stage that [`StageDemand`] found demanded.
#[derive(Debug, Default)]
pub struct DemandedValues(HashSet<SSAValue>);

impl DemandedValues {
    /// Whether some function of the stage demands `value`. A value the
    /// analysis never reached, such as one created after it ran, is not
    /// demanded.
    pub fn is_demanded(&self, value: SSAValue) -> bool {
        self.0.contains(&value)
    }
}

impl<L: 'static> AnalysisKind for StageDemand<L> {
    type Key = CompileStage;
    type Output = DemandedValues;
}

impl<S, L> Analysis<S> for StageDemand<L>
where
    S: StageMeta + StageQuery + HasStageInfo<L>,
    S: for<'ir> InterpDispatch<
        SparseBackwardTransfer<
            'ir,
            S,
            Demand,
            InterpreterError,
            OutputDemandAnalysis,
            SameStageLinker,
            StrongDemand,
        >,
    >,
    L: Dialect + HasCallableBody + FunctionOps<L::Type> + 'static,
{
    fn run(db: &Database<S>, stage: &CompileStage) -> Result<DemandedValues, AnalysisError> {
        let program = db.program();
        let info: &StageInfo<L> = program
            .stage(*stage)
            .and_then(HasStageInfo::try_stage_info)
            .ok_or(AnalysisError::UnknownStage)?;
        let mut demanded = DemandedValues::default();
        let roots = info
            .staged_function_arena()
            .iter()
            .flat_map(|function| function.specializations())
            .filter(|specialization| !specialization.is_invalidated());
        for specialization in roots {
            let outputs = vec![Demand::Live; Self::num_outputs(info, specialization)];
            let analyzed = DemandAnalysis::<S, InterpreterError>::new(program)
                .analyze(*stage, Callee::Specialized(specialization.id()), outputs)
                .map_err(AnalysisError::failed::<Self>)?;
            for context in analyzed.contexts() {
                // SSA ids are per stage, so keep only this stage's contexts.
                if analyzed
                    .callable_of(context)
                    .is_none_or(|target| target.stage != *stage)
                {
                    continue;
                }
                // `Dead` is the lattice's bottom and is not stored, so every
                // stored fact is `Live`; the filter does not rely on that.
                demanded.0.extend(
                    analyzed
                        .facts(context)
                        .filter(|(_, fact)| **fact == Demand::Live)
                        .map(|(value, _)| value),
                );
            }
        }
        Ok(demanded)
    }
}

impl<L> StageDemand<L>
where
    L: Dialect + HasCallableBody + FunctionOps<L::Type>,
{
    /// How many values `specialization` returns: the operand count of the
    /// first `return` of its callable body, at any depth, or zero if it has
    /// none, as in a function that never returns. Only the callable body is
    /// walked, the body the analysis runs. The bodies of callables nested in
    /// it are not walked: their returns exit them.
    // TODO: once signatures carry every return type (#887), read the count
    // from the signature and drop this walk, the `kirin-function` dependency
    // and the `FunctionOps` bound. Then fix the signatures of the tests
    // `every_returned_value_is_demanded` and
    // `a_function_returning_nothing_demands_nothing`, which declare `-> i64`
    // but return two values and none.
    fn num_outputs(info: &StageInfo<L>, specialization: &SpecializedFunctionInfo<L>) -> usize {
        let definition = specialization.definition().expect_info(info).definition();
        let blocks: Vec<Block> = match definition.callable_body() {
            Some(Body::Block(block)) => vec![block],
            Some(Body::CFG(cfg)) => cfg.blocks(info).collect(),
            // The analysis does not run graph bodies, so their count is moot.
            _ => return 0,
        };
        for block in blocks {
            for stmt in block.statements(info).chain(block.terminator(info)) {
                if let Some(count) = Self::return_count(info, stmt) {
                    return count;
                }
            }
        }
        0
    }

    /// The operand count of the first `return` in `root` or in a body nested
    /// in it, or `None` if there is none. The bodies of callables nested in
    /// `root` are not walked: their returns exit them.
    fn return_count(info: &StageInfo<L>, root: Statement) -> Option<usize> {
        let mut outputs = None;
        PreOrder::walk(info, root, |info, stmt| {
            let op = stmt.expect_info(info).definition();
            if op.callable_body().is_some() {
                return WalkResult::Skip;
            }
            if op.as_return().is_none() {
                return WalkResult::Advance;
            }
            outputs = Some(op.arguments().count());
            WalkResult::Interrupt
        });
        outputs
    }
}
