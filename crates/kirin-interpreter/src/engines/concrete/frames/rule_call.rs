//! A suspended compiler rule stores its call boundary inline. CallBoundary owns
//! the activation, so the driver pushes only the callee's body walker. The
//! suspended rule remembers the original statement to bind its results.
use super::{CallBodyTraversal, Completion, DefaultCallBodyTraversal, call_frame::CallBoundary};
use crate::{
    CallServices, ConcreteInterpreterCore, ConcreteRules, ConcreteStep, EnvIndex, Frame,
    FrameEffect, FrameEngine, InterpLocation, InterpreterError, SameStageLinker,
};
use kirin_ir::{Dialect, Product, StageInfo, StageMeta, Statement};
use std::convert::Infallible;

pub(crate) struct RuleCall<V, K> {
    call: CallBoundary<V>,
    continuation: K,
    index: EnvIndex,
    statement: Statement,
}

impl<V, K> RuleCall<V, K> {
    pub(crate) fn new(
        site: InterpLocation,
        target: crate::LinkTarget,
        args: Product<V>,
        continuation: K,
    ) -> Self {
        Self {
            call: CallBoundary::linked(target, args),
            continuation,
            index: site.index,
            statement: site.statement,
        }
    }
}

type RuleEffect<V, K, F> = FrameEffect<RuleCall<V, K>, Completion<V>, F>;

trait Resume<V, K>: FrameEngine {
    fn resume<F>(
        &mut self,
        site: InterpLocation,
        continuation: K,
        values: Product<V>,
    ) -> Result<RuleEffect<V, K, F>, Self::Error>;
}

impl<S: StageMeta, V: Clone, E: From<InterpreterError>, Lk, F> Resume<V, Infallible>
    for ConcreteInterpreterCore<'_, S, V, E, Lk, F>
{
    fn resume<T>(
        &mut self,
        _: InterpLocation,
        never: Infallible,
        _: Product<V>,
    ) -> Result<RuleEffect<V, Infallible, T>, E> {
        match never {}
    }
}

impl<L: Dialect, V: Clone, E: From<InterpreterError>, F, R, K> Resume<V, K>
    for ConcreteInterpreterCore<'_, StageInfo<L>, V, E, SameStageLinker, F, &mut R>
where
    StageInfo<L>: crate::StageQuery,
    R: ConcreteRules<L, K, Value = V, Error = E>,
{
    fn resume<T>(
        &mut self,
        site: InterpLocation,
        continuation: K,
        values: Product<V>,
    ) -> Result<RuleEffect<V, K, T>, E> {
        match self.rules.resume(continuation, values)? {
            ConcreteStep::Values(values) => {
                let info = self
                    .program()
                    .stage(site.stage)
                    .ok_or_else(|| E::from(InterpreterError::MissingStage(site.stage)))?;
                self.bind_results(site.index, site.statement.definition(info), values)?;
                Ok(FrameEffect::Done)
            }
            ConcreteStep::Return(values) => Ok(FrameEffect::Complete(Completion::Returned(values))),
            ConcreteStep::Call {
                symbol,
                args,
                continuation,
            } => Ok(FrameEffect::Continue(RuleCall::new(
                site,
                self.rule_callee(site.stage, symbol)?,
                args,
                continuation,
            ))),
        }
    }
}

impl<I, F, V, K, E> Frame<I, F> for RuleCall<V, K>
where
    I: Resume<V, K, Error = E> + CallServices<Value = V, Error = E>,
    E: From<InterpreterError>,
    DefaultCallBodyTraversal: CallBodyTraversal<V, E, F>,
{
    type Completion = Completion<V>;

    #[inline(always)]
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
        let site = InterpLocation {
            stage: self.call.stage,
            index: self.index,
            statement: self.statement,
        };
        let values = self.call.finish(completion, interp)?;
        interp.resume(site, self.continuation, values)
    }
}

#[cfg(test)]
mod tests {
    use super::RuleCall;
    use crate::CallFrame;

    #[test]
    fn rule_continuation_fits_in_an_ordinary_call_frame() {
        // Representative inline values and continuation. A rule consumes its
        // own return product and remembers only the caller and statement.
        type Payload = [u64; 3];
        assert!(size_of::<RuleCall<Payload, Payload>>() <= size_of::<CallFrame<Payload>>());
    }
}
