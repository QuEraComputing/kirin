//! Single-language statement dispatch for a compiler-owned evaluator.
use super::frames::{FrameStackItem, RuleCall};
use crate::{
    ConcreteInterpreterCore, Env, EnvIndex, InterpLocation, InterpreterError, SameStageLinker,
    SparseForwardEffect, StageQuery, StatementDispatch,
};
use kirin_ir::{CompileStage, Dialect, Product, StageInfo, Statement, Symbol};
use std::convert::Infallible;

/// Disposition of one concrete instruction. The default continuation
/// type is uninhabited for evaluators that never request nested calls.
pub enum ConcreteStep<V, K = Infallible> {
    /// Bind the statement's SSA results, then continue execution.
    Values(Product<V>),
    /// End a callable block with these values. A graph uses its declared yields.
    Return(Product<V>),
    /// Invoke a same-stage function and resume this rule with its return values.
    Call {
        symbol: Symbol,
        args: Product<V>,
        continuation: K,
    },
}

/// Stateful rules for an existing dialect, selected by
/// [`crate::ConcreteInterpreter::with_rules`]. Implement this on a local type when
/// you need borrowed state or cannot implement [`crate::Interpretable`] on
/// the dialect. The default interpreter remains available for general
/// control effects, custom linkers and explicit continuations.
///
/// The interpreter reads the statement's operands before dispatch and
/// checks arity when binding its results. Use [`ConcreteStep::Call`] to
/// suspend a rule. The frame stack owns the continuation until the callee
/// returns. Nested calls and repeated invocations use the same driver,
/// with a fresh activation for each call.
pub trait ConcreteRules<L: Dialect, K = Infallible> {
    type Value: Clone;
    type Error: From<InterpreterError>;

    fn evaluate(
        &mut self,
        op: &L,
        args: Product<Self::Value>,
    ) -> Result<ConcreteStep<Self::Value, K>, Self::Error>;

    /// Complete a suspended rule or request another call. By default a
    /// call forwards its results unchanged to the original statement.
    fn resume(
        &mut self,
        _continuation: K,
        values: Product<Self::Value>,
    ) -> Result<ConcreteStep<Self::Value, K>, Self::Error> {
        Ok(ConcreteStep::Values(values))
    }
}

impl<L, V, E, K, R> StatementDispatch
    for ConcreteInterpreterCore<
        '_,
        StageInfo<L>,
        V,
        E,
        SameStageLinker,
        FrameStackItem<V, E, K>,
        &mut R,
    >
where
    L: Dialect,
    StageInfo<L>: StageQuery,
    V: Clone,
    E: From<InterpreterError>,
    R: ConcreteRules<L, K, Value = V, Error = E>,
{
    #[inline(always)]
    fn run_statement(
        &mut self,
        stage: CompileStage,
        statement: Statement,
        index: EnvIndex,
    ) -> Result<Self::Effect, E> {
        let info = self
            .program()
            .stage(stage)
            .ok_or_else(|| E::from(InterpreterError::MissingStage(stage)))?;
        let op = statement.definition(info);
        let mut args = Product::new();
        for operand in op.arguments() {
            args.0.push(self.env_read(index, *operand)?);
        }
        match self.rules.evaluate(op, args)? {
            ConcreteStep::Values(values) => {
                self.bind_results(index, op, values)?;
                Ok(SparseForwardEffect::Next)
            }
            ConcreteStep::Return(values) => Ok(SparseForwardEffect::Return(values)),
            ConcreteStep::Call {
                symbol,
                args,
                continuation,
            } => Ok(SparseForwardEffect::Push {
                frame: FrameStackItem::rule(RuleCall::new(
                    InterpLocation {
                        stage,
                        statement,
                        index,
                    },
                    self.rule_callee(stage, symbol)?,
                    args,
                    continuation,
                )),
                // RuleCall writes back at the original statement and resumes
                // the walker with Done, just like an ordinary function call.
                results: Product::new(),
            }),
        }
    }
}

impl<L: Dialect, V: Clone, E: From<InterpreterError>, F, R>
    ConcreteInterpreterCore<'_, StageInfo<L>, V, E, SameStageLinker, F, &mut R>
where
    StageInfo<L>: crate::StageQuery,
{
    // Only this SameStageLinker implementation reuses a successful resolution.
    // The program is borrowed immutably, and symbols are local to their stage.
    // Each invocation still discovers the body and creates fresh SSA bindings.
    pub(super) fn rule_callee(
        &mut self,
        stage: CompileStage,
        symbol: kirin_ir::Symbol,
    ) -> Result<crate::LinkTarget, E> {
        if let Some((cached_stage, cached_symbol, target)) = self.last_rule_target
            && stage == cached_stage
            && symbol == cached_symbol
        {
            return Ok(target);
        }
        let target =
            crate::CallServices::resolve_callee(self, stage, &crate::Callee::Named(symbol))?;
        self.last_rule_target = Some((stage, symbol, target));
        Ok(target)
    }

    #[inline(always)]
    pub(super) fn bind_results(
        &mut self,
        index: EnvIndex,
        op: &L,
        values: Product<V>,
    ) -> Result<(), E> {
        // Check arity before making any writes, including for wide ops.
        let expected = op.results().count();
        if values.len() != expected {
            return Err(InterpreterError::ProductArityMismatch {
                expected,
                actual: values.len(),
            }
            .into());
        }
        for (slot, value) in op.results().zip(values) {
            self.env_write(index, (*slot).into(), value)?;
        }
        Ok(())
    }
}
