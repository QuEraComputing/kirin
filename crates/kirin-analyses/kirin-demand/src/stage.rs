use std::collections::HashSet;
use std::marker::PhantomData;

use kirin_database::{Analysis, AnalysisError, AnalysisKind, Database};
use kirin_interpreter::{
    Callee, InterpDispatch, InterpreterError, Linker, SameStageLinker, SparseBackwardTransfer,
    StageQuery, StrongDemand,
};
use kirin_ir::{CompileStage, Dialect, HasSignature, HasStageInfo, SSAValue, StageInfo, StageMeta};

use crate::{Demand, DemandAnalysis, OutputDemandAnalysis};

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
            let outputs = vec![Demand::Live; returns.len()];
            let analyzed = DemandAnalysis::<S, InterpreterError>::new(program)
                .with_linker(Lk::default())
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
