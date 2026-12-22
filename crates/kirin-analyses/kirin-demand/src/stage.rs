use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;

use kirin_database::{Analysis, AnalysisError, AnalysisKind, Database};
use kirin_interpreter::{
    Callee, InterpDispatch, InterpreterError, Linker, SameStageLinker, SparseBackwardTransfer,
    StageQuery, StrongDemand,
};
use kirin_ir::{
    CompileStage, Dialect, HasSignature, HasStageInfo, Product, SSAValue, StageInfo, StageMeta,
};

use crate::{Demand, DemandAnalysis, DemandSummaryKey, OutputDemandAnalysis};

/// Strong demand over a whole stage of language `L`: the values some function
/// of the stage needs to compute what it returns or the effects it has.
///
/// Every live specialization is a root, with every value it returns demanded,
/// so every function counts as an entry point. How many values a root
/// returns is read from its signature, so a live specialization whose
/// definition is gone or declares no signature fails the analysis. A value
/// is demanded if any root, or any function a root calls, demands it.
///
/// A call is analyzed only when one of its results is demanded, so an
/// argument of a call whose results are all unused is not demanded, even if
/// the callee has effects that read it.
///
/// Each context, a function under one output request, is solved once across
/// all roots: a root's analysis reuses the responses of the contexts earlier
/// roots solved, and a root an earlier analysis already solved with every
/// output demanded is skipped.
///
/// It resolves calls with the linker `Lk`, [`SameStageLinker`] by default; a
/// language whose calls cross stages uses
/// [`CrossStageLinker`](kirin_interpreter::CrossStageLinker). Only the
/// analyzed stage's values are collected: a callee in another stage gets its
/// facts from that stage's own `StageDemand`. Errors are reported as
/// [`InterpreterError`].
pub struct StageDemand<L, Lk = SameStageLinker>(PhantomData<fn() -> (L, Lk)>);

/// The values of one stage that [`StageDemand`] found demanded.
#[derive(Debug, Default)]
pub struct DemandedValues(HashSet<SSAValue>);

impl DemandedValues {
    /// Whether some function of the stage demands `value`. A value the
    /// analysis never reached, such as one created after it ran, is not
    /// demanded. Neither is a value in the body of a nested callable that is
    /// not itself a specialization; lambdas fail the analysis instead, since
    /// demand does not support closures.
    pub fn is_demanded(&self, value: SSAValue) -> bool {
        self.0.contains(&value)
    }
}

impl<L: 'static, Lk: 'static> AnalysisKind for StageDemand<L, Lk> {
    type Key = CompileStage;
    type Output = DemandedValues;
}

impl<S, L, Lk> Analysis<S> for StageDemand<L, Lk>
where
    S: StageMeta + StageQuery + HasStageInfo<L>,
    S: for<'ir> InterpDispatch<
        SparseBackwardTransfer<
            'ir,
            S,
            Demand,
            InterpreterError,
            OutputDemandAnalysis,
            Lk,
            StrongDemand,
        >,
    >,
    L: Dialect + HasSignature<L> + 'static,
    Lk: Linker<S> + Default + 'static,
{
    fn run(db: &Database<S>, stage: &CompileStage) -> Result<DemandedValues, AnalysisError> {
        let program = db.program();
        let info: &StageInfo<L> = program
            .stage(*stage)
            .and_then(HasStageInfo::try_stage_info)
            .ok_or(AnalysisError::UnknownStage)?;
        let mut demanded = DemandedValues::default();
        // The response of every context solved so far, for later analyses to
        // reuse instead of solving it again.
        let mut summaries: HashMap<DemandSummaryKey, Product<Demand>> = HashMap::new();
        let roots = info
            .staged_function_arena()
            .iter()
            .flat_map(|function| function.specializations())
            .filter(|specialization| !specialization.is_invalidated());
        for specialization in roots {
            // A live specialization's definition always declares a signature,
            // unless a rewrite removed it or replaced it with one that does
            // not.
            let returns = specialization.return_types(info).ok_or_else(|| {
                AnalysisError::failed::<Self>(format!(
                    "specialization {:?} has no signature",
                    specialization.id()
                ))
            })?;
            let outputs: Product<Demand> = vec![Demand::Live; returns.len()].into_iter().collect();
            let root = Callee::Specialized(specialization.id());
            // A root an earlier analysis solved as a callee with every output
            // demanded already has its facts collected.
            let target = Lk::default()
                .resolve(program, *stage, &root)
                .map_err(AnalysisError::failed::<Self>)?;
            if summaries.contains_key(&DemandSummaryKey::exact(target, outputs.clone())) {
                continue;
            }
            let analyzed = DemandAnalysis::<S, InterpreterError>::new(program)
                .with_linker(Lk::default())
                .with_summaries(&summaries)
                .analyze(*stage, root, outputs)
                .map_err(AnalysisError::failed::<Self>)?;
            for context in analyzed.contexts() {
                // Skip the shared key a callee's requests fall into once its
                // budget is used up (`outputs()` is `None`): its response
                // covers only the requests this analysis sent it, so reusing
                // it for another root could miss demand.
                if context.outputs().is_some()
                    && let Some(response) = analyzed.response(context)
                {
                    summaries.insert(context.clone(), response);
                }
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
