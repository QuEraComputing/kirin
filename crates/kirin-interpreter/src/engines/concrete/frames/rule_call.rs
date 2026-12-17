//! A suspended compiler rule stores its call boundary inline. CallBoundary owns
//! the activation, so the driver pushes only the callee's body walker. The
//! surrounding body frame owns the instruction's SSA result slots.
use super::{CallBodyTraversal, Completion, DefaultCallBodyTraversal, call_frame::CallBoundary};
use crate::{
    CallServices, ConcreteInterpreterCore, ConcreteRules, ConcreteStep, Frame, FrameEffect,
    FrameEngine, InterpreterError, SameStageLinker,
};
use kirin_ir::{CompileStage, Dialect, Product, StageInfo, StageMeta, Symbol};
use std::convert::Infallible;

pub(crate) struct RuleCall<V, K> {
    call: CallBoundary<V>,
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
            call: CallBoundary::new(stage, symbol.into(), args),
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

impl<I, F, V, K, E> Frame<I, F> for RuleCall<V, K>
where
    I: Resume<V, K, Error = E> + CallServices<Value = V, Error = E>,
    E: From<InterpreterError>,
    DefaultCallBodyTraversal: CallBodyTraversal<V, E, F>,
{
    type Completion = Completion<V>;

    fn step_into(self, interp: &mut I) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        let (call, child) = self.call.enter::<DefaultCallBodyTraversal, _, _>(interp)?;
        Ok(FrameEffect::Push {
            parent: Self { call, ..self },
            child,
        })
    }

    fn resume_done_into(self, _: &mut I) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        Err(InterpreterError::Custom("rule call missing return product").into())
    }

    fn resume_into(
        self,
        completion: Completion<V>,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        let stage = self.call.stage;
        let values = self.call.finish(completion, interp)?;
        match interp.resume(self.continuation, values)? {
            ConcreteStep::Values(values) => Ok(FrameEffect::Complete(Completion::Finished(values))),
            ConcreteStep::Return(values) => Ok(FrameEffect::Complete(Completion::Returned(values))),
            ConcreteStep::Call {
                symbol,
                args,
                continuation,
            } => Ok(FrameEffect::Continue(Self::new(
                stage,
                symbol,
                args,
                continuation,
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RuleCall;
    use crate::CallFrame;

    #[test]
    fn rule_continuation_fits_in_an_ordinary_call_frame() {
        // Representative inline values and continuation. A rule consumes its
        // own return product and never needs the caller's SSA destination.
        type Payload = [u64; 3];
        assert!(size_of::<RuleCall<Payload, Payload>>() <= size_of::<CallFrame<Payload>>());
    }
}
