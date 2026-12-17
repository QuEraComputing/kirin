use kirin_ir::{CompileStage, Product, SSAValue, Statement};

use crate::{
    DiGraphQueries, EnvIndex, Frame, FrameEffect, InterpreterError, SSABinding,
    SparseForwardEffect, SparseForwardInterp, StatementDispatch,
};

use super::{CallRequest, Completion};

/// Representation-specific walker for a [`DiGraph`](kirin_ir::DiGraph) body: bind
/// entry arguments to the graph's boundary ports, run the node statements in
/// topological (dependency) order, and complete
/// [`Finished`](Completion::Finished) with the graph's declared yields.
///
/// Traversal mechanics only. A `DiGraphFrame` does not own an activation and
/// does not know whether it is a callable graph-function body
/// ([`CallFrame`](crate::CallFrame) → `DiGraphFrame`, where the yields become the call's
/// returned values) or a graph nested inside another body (dialect frame →
/// `DiGraphFrame`, where the yields return to the pushing operation): the
/// parent interprets the completion.
///
/// The concrete execution policy requires a DAG: directed cycles are
/// rejected when the walk plan is built
/// ([`GraphHasCycle`](InterpreterError::GraphHasCycle)). This is a property
/// of this walker, not of the IR — a `DiGraph` may represent cycles.
///
/// Pure construction — the walk plan is fetched and the ports are bound on
/// the first `step`, so a dialect frame can build one without engine access
/// (the same lazy pattern as [`BlockFrame`](super::BlockFrame)). CFG control
/// flow (`Jump`/`Branch`) and `Yield`/`Return` are errors inside a graph: a
/// digraph's outputs are its declared yields, not a statement effect.
pub struct DiGraphFrame<V, E> {
    stage: CompileStage,
    index: EnvIndex,
    state: State<V>,
    /// Result slots awaiting a pushed child frame's completion values.
    resume_slots: Option<Product<SSAValue>>,
    _marker: std::marker::PhantomData<fn() -> (V, E)>,
}

/// Binding the ports consumes the arguments; only a suspended graph needs
/// to carry a schedule and its declared yields.
enum State<V> {
    Pending {
        graph: kirin_ir::DiGraph,
        args: Product<V>,
    },
    Active {
        schedule: std::collections::VecDeque<Statement>,
        yields: Vec<SSAValue>,
    },
}

impl<V, E> DiGraphFrame<V, E>
where
    V: Clone,
    E: From<InterpreterError>,
{
    /// Walk `graph`, binding `args` to its boundary ports on the first step.
    pub fn new(
        stage: CompileStage,
        index: EnvIndex,
        graph: kirin_ir::DiGraph,
        args: Product<V>,
    ) -> Self {
        Self {
            stage,
            index,
            state: State::Pending { graph, args },
            resume_slots: None,
            _marker: std::marker::PhantomData,
        }
    }
}

impl<I, F, V, E> Frame<I, F> for DiGraphFrame<V, E>
where
    I: DiGraphQueries<Value = V, Error = E> + StatementDispatch + SparseForwardInterp<Frame = F>,
    F: From<CallRequest<V>>,
    V: Clone,
    E: From<InterpreterError>,
{
    type Completion = Completion<V>;

    /// Execute scheduled nodes until the graph suspends or completes.
    #[inline(always)]
    fn step_into(mut self, interp: &mut I) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        let (mut schedule, yields) = match self.state {
            State::Pending { graph, args } => {
                let plan = interp.digraph_walk_plan(self.stage, graph)?;
                if plan.ports.len() != args.len() {
                    return Err(E::from(InterpreterError::ProductArityMismatch {
                        expected: plan.ports.len(),
                        actual: args.len(),
                    }));
                }
                for (port, value) in plan.ports.iter().copied().zip(args) {
                    interp.env_write(self.index, SSAValue::from(port), value)?;
                }
                (plan.schedule.into(), plan.yields)
            }
            State::Active { schedule, yields } => (schedule, yields),
        };
        while let Some(statement) = schedule.pop_front() {
            let child = match interp.run_statement(self.stage, statement, self.index)? {
                SparseForwardEffect::Next => continue,
                SparseForwardEffect::Push { frame, results } => {
                    self.resume_slots = Some(results);
                    frame
                }
                SparseForwardEffect::Call(call) => {
                    CallRequest::pending(self.stage, self.index, call).into()
                }
                SparseForwardEffect::Jump(_) | SparseForwardEffect::Branch(_) => {
                    return Err(E::from(InterpreterError::CFGControlFlowInStructuredBody));
                }
                SparseForwardEffect::Yield(_) => {
                    return Err(E::from(InterpreterError::Custom(
                        "yield inside a digraph body (a digraph's outputs are its declared yields)",
                    )));
                }
                SparseForwardEffect::Return(_) => {
                    return Err(E::from(InterpreterError::Custom(
                        "return inside a digraph body",
                    )));
                }
            };
            self.state = State::Active { schedule, yields };
            return Ok(FrameEffect::Push {
                parent: self,
                child,
            });
        }

        let mut values = Product::new();
        for value in yields {
            values.0.push(interp.env_read(self.index, value)?);
        }
        Ok(FrameEffect::Complete(Completion::Finished(values)))
    }

    /// A child finished without a payload (e.g. a returned call whose results
    /// are already written): resume the schedule.
    fn resume_done_into(self, _interp: &mut I) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        Ok(FrameEffect::Continue(self))
    }

    /// A child bubbled a completion: a pushed frame's values land in the
    /// push's result slots. A `Returned` cannot bubble out of a graph node —
    /// a digraph has no function-return convention.
    fn resume_into(
        mut self,
        completion: Completion<V>,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        match completion {
            Completion::Finished(values) | Completion::Yielded(values) => {
                let slots = self.resume_slots.take().ok_or_else(|| {
                    E::from(InterpreterError::Custom(
                        "digraph resume without result slots",
                    ))
                })?;
                interp.bind_values(self.index, slots.as_slice(), values)?;
                Ok(FrameEffect::Continue(self))
            }
            Completion::Returned(_) => Err(E::from(InterpreterError::Custom(
                "return bubbled into a digraph body",
            ))),
        }
    }
}
