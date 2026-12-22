//! A suspended compiler rule. CallFrame owns the activation and the
//! surrounding body frame owns the instruction's SSA result slots.
use super::{CallRequest, Completion};
use crate::{
    ConcreteInterpreterCore, ConcreteRules, ConcreteStep, Frame, FrameEffect, FrameEngine,
    InterpreterError, SameStageLinker,
};
use kirin_ir::{CompileStage, Dialect, Product, StageInfo, StageMeta, Symbol};
use std::convert::Infallible;

pub(crate) struct RuleCall<V, K> {
    stage: CompileStage,
    request: Option<CallRequest<V>>,
    continuation: K,
}

impl<V, K> RuleCall<V, K> {
    pub(crate) fn new(
        stage: CompileStage,
        symbol: Symbol,
        args: Product<V>,
        continuation: K,
    ) -> Self {
        Self {
            stage,
            request: Some(CallRequest::root(stage, symbol.into(), args)),
            continuation,
        }
    }
}

trait Resume<V, K>: FrameEngine {
    fn resume(
        &mut self,
        continuation: K,
        values: Product<V>,
    ) -> Result<ConcreteStep<V, K>, Self::Error>;
}

impl<S: StageMeta, V: Clone, E: From<InterpreterError>, Lk, F> Resume<V, Infallible>
    for ConcreteInterpreterCore<'_, S, V, E, Lk, F>
{
    fn resume(&mut self, never: Infallible, _: Product<V>) -> Result<ConcreteStep<V>, E> {
        match never {}
    }
}

impl<L: Dialect, V: Clone, E: From<InterpreterError>, F, R, K> Resume<V, K>
    for ConcreteInterpreterCore<'_, StageInfo<L>, V, E, SameStageLinker, F, &mut R>
where
    R: ConcreteRules<L, K, Value = V, Error = E>,
{
    fn resume(&mut self, continuation: K, values: Product<V>) -> Result<ConcreteStep<V, K>, E> {
        self.rules.resume(continuation, values)
    }
}

impl<I, F, V, K> Frame<I, F> for RuleCall<V, K>
where
    I: Resume<V, K>,
    I::Error: From<InterpreterError>,
    F: From<CallRequest<V>>,
{
    type Completion = Completion<V>;

    fn step_into(mut self, _: &mut I) -> Result<FrameEffect<Self, Completion<V>, F>, I::Error> {
        let request = self
            .request
            .take()
            .ok_or(InterpreterError::Custom("missing rule call"))?;
        Ok(FrameEffect::Push {
            parent: self,
            child: request.into(),
        })
    }

    fn resume_done_into(self, _: &mut I) -> Result<FrameEffect<Self, Completion<V>, F>, I::Error> {
        Err(InterpreterError::Custom("rule call missing return product").into())
    }

    fn resume_into(
        self,
        completion: Completion<V>,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Completion<V>, F>, I::Error> {
        let Completion::Returned(values) = completion else {
            return Err(InterpreterError::Custom("expected call return").into());
        };
        match interp.resume(self.continuation, values)? {
            ConcreteStep::Values(values) => Ok(FrameEffect::Complete(Completion::Finished(values))),
            ConcreteStep::Return(values) => Ok(FrameEffect::Complete(Completion::Returned(values))),
            ConcreteStep::Call {
                symbol,
                args,
                continuation,
            } => Ok(FrameEffect::Continue(Self::new(
                self.stage,
                symbol,
                args,
                continuation,
            ))),
        }
    }
}
