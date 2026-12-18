//! Dialect selection for the concrete rule adapter.
use crate::{Callee, InterpreterError, LinkTarget, Linker, SameStageLinker, StageQuery};
use kirin_ir::{CompileStage, Dialect, HasStageInfo, Program, StageInfo};
use std::marker::PhantomData;

/// Same-stage linker selected by [`crate::ConcreteInterpreter::with_rules`].
/// The dialect parameter identifies the operations the borrowed rules accept.
pub struct RuleLinker<L>(pub(super) PhantomData<fn() -> L>);

impl<L: Dialect> RuleLinker<L> {
    #[inline(always)]
    pub(super) fn stage<S: StageQuery + HasStageInfo<L>>(
        program: &Program<S>,
        stage: CompileStage,
    ) -> Result<&StageInfo<L>, InterpreterError> {
        program
            .stage(stage)
            .ok_or_else(|| match program.stage_status(stage) {
                Some(status) => InterpreterError::UnavailableStage(stage, status),
                None => InterpreterError::MissingStage(stage),
            })?
            .try_stage_info()
            .ok_or(InterpreterError::MissingStageInfo(stage))
    }
}

impl<S: StageQuery + HasStageInfo<L>, L: Dialect> Linker<S> for RuleLinker<L> {
    fn resolve(
        &self,
        program: &Program<S>,
        stage: CompileStage,
        callee: &Callee,
    ) -> Result<LinkTarget, InterpreterError> {
        // Reject a mismatched root even when its body has no statements.
        Self::stage(program, stage)?;
        SameStageLinker.resolve(program, stage, callee)
    }
}
