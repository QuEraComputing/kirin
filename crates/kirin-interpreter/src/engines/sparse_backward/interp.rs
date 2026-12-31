//! The sparse backward demand engine (strong liveness / neededness).
//!
//! # The analysis
//!
//! A **sparse backward** fact is one lattice element per SSA value: *how
//! strongly is this value needed?* For strong (true) liveness the lattice is
//! two-point (demanded or not): a value is demanded iff it transitively feeds
//! a *root* — a requested output, a control root (a branch condition, loop
//! bounds), or an impure ordinary statement. Dead code demands nothing. The
//! fact does not vary by program point, so it anchors to [`SSAValue`]s;
//! per-point live sets are the dense analysis's product (`ClassicLiveness`),
//! not this one's.
//!
//! # Layering
//!
//! [`SparseBackwardInterpreter`] is the public engine. Internally it is a
//! wrapper over a [`StandardFixpointInterpreter`] driving a
//! [`SparseBackwardTransfer`]:
//!
//! - **[`SparseBackwardTransfer`]** is the [`Interp`] delegate and the target
//!   of rule dispatch: program access, the linker, the analysis, and
//!   the demand facts (one [`EnvStore`] environment per selected
//!   context), the discovered contexts' metadata, the dispatch location, the
//!   facts that changed, and the pending call activations.
//! - the **[`StandardFixpointInterpreter`]** driver owns the worklist and the
//!   call-boundary callers ([`DemandCallers`]); after each work item it drains
//!   the changed facts and reruns their dependents.
//!
//! # Work is a statement; a fact is a value
//!
//! A work item is `(EnvIndex, Statement)`: rerun one statement's rule in one
//! context. A fact is keyed `(EnvIndex, SSAValue)`. When a value's demand
//! rises (an [`EnvStore::join`] that reports a change), the driver reruns the
//! statements that translate it, which SSA topology determines:
//!
//! - a statement **result** → the defining statement's backward rule;
//! - a **block argument** → its directly owning structured statement, or each
//!   indexed CFG predecessor block's terminator;
//! - a nested graph **port** → the statement owning the graph boundary;
//! - a callable graph **port** → its registered callers.
//!
//! Requested outputs merge directly into the operands of the context's return
//! sites (declared through [`declare_return`](SparseBackwardInterp::declare_return))
//! or the ordered yields of a callable digraph.
//!
//! Call rules return [`SparseBackwardEffect::Call`]; the [`DemandFrame`]
//! summarizes the call: it selects the callee's context (allocating its
//! environment at once), queues its discovery, and registers the one
//! dependency topology does not imply: callee parameter facts → the caller's
//! call statement. Discovery itself stays deferred until the work completes.
//! Facts only rise in a finite-height lattice and the analysis selects summaries from
//! a bounded space, so one shared worklist converges — recursion included — with no
//! nested fixpoints, no widening, and no frames for structured control.

use std::collections::{HashMap, HashSet, VecDeque};
use std::marker::PhantomData;
use std::mem;

use kirin_ir::{
    Block, CompileStage, HasArguments, HasBottom, HasResults, HasTop, IsPure, Lattice, Product,
    Program, SSAKind, SSAValue, StageMeta, Statement, Symbol,
};

use super::{DemandFrame, SparseBackwardAnalysis};
use crate::core::query;
use crate::{
    AbstractInterpreter, AnalysisResults, Body, CallEffect, Callee, EnvIndex, EnvStore,
    FixpointProfile, Interp, InterpDispatch, InterpLocation, InterpreterError, LinkTarget, Linker,
    SameStageLinker, SparseBackwardSemantic, StageQuery, StandardFixpointInterpreter, StrongDemand,
    TerminatorArgs, WorkAnalysis,
};

// ===========================================================================
// Effect + dialect-facing trait
// ===========================================================================

/// What a backward rule produced.
///
/// Rules raise facts imperatively through
/// [`raise_fact`](SparseBackwardInterp::raise_fact) (or its [`DemandInterp`]
/// spelling [`demand`](DemandInterp::demand)), which joins into the rule's
/// callable context at once, and finish with [`Next`](Self::Next). A call
/// rule returns [`Call`](Self::Call) instead.
pub enum SparseBackwardEffect<V> {
    /// The rule is done.
    Next,
    /// Cross a call: `inputs` are the facts on the call's results, `outputs`
    /// the caller's argument slots. The engine raises the callee's current
    /// parameter facts on those arguments.
    Call(CallEffect<V>),
}

/// [`SparseBackwardShape`](crate::SparseBackwardShape)-engine flavor: the
/// *shape-generic* fact mechanics plus [`SparseBackwardEffect`]. Any
/// sparse-backward semantics ([`StrongDemand`] today, downstream keys
/// tomorrow) shares this surface: read a converged per-value fact, raise a
/// fact, query the block
/// boundary facts terminator/structured rules map across, and declare a
/// callable's return sites. Rules are context-blind: they name bare SSA values and output
/// positions, and the engine qualifies them with the callable context the
/// dispatching work carries.
///
/// Semantics-specific vocabulary lives in helper traits on top — strong
/// liveness's is [`DemandInterp`].
pub trait SparseBackwardInterp:
    Interp<Effect = SparseBackwardEffect<<Self as Interp>::Value>>
{
    /// The converged fact for `value` (bottom if absent).
    fn fact(&self, value: impl Into<SSAValue>) -> Result<Self::Value, Self::Error>;

    /// Join `fact` into `value`'s fact in the dispatched context.
    ///
    /// The engine moves the fact and never inspects it — which element of the
    /// lattice a rule raises is the semantics' business, not the shape's.
    fn raise_fact(
        &mut self,
        value: impl Into<SSAValue>,
        fact: Self::Value,
    ) -> Result<(), Self::Error>;

    /// The parameters of `block` (for mapping parameter facts onto edge or
    /// carried arguments in terminator/structured rules).
    fn block_params(&self, block: Block) -> Result<Vec<SSAValue>, Self::Error>;

    /// The operands of `block`'s terminator — a structured body's yield slots.
    fn terminator_args(&self, block: Block) -> Result<TerminatorArgs, Self::Error>;

    /// Declare the dispatched statement a return site whose operand `i`
    /// carries this callable context's output `i`. Demand requested on an
    /// output merges directly into those operands. Every return site of one
    /// callable must declare the same arity.
    fn declare_return(&mut self, operands: &[SSAValue]) -> Result<(), Self::Error>;
}

/// [`StrongDemand`]'s helper vocabulary on top of the shape-generic
/// [`SparseBackwardInterp`]: demand is the ⊤ fact, and the purity-aware
/// neededness transfer is the ordinary-dialect one-liner. Strong-liveness
/// rules (`impl Interpretable<I, StrongDemand>`) bound on this trait.
///
/// Pinned to `Semantics = StrongDemand` via the supertrait (rustc elaborates
/// supertraits, so rules bounding `I: DemandInterp` need no extra clauses),
/// and blanket-implemented for every strong-demand sparse-backward engine.
/// [`HasTop`] rides in the same supertrait as an associated-type bound rather
/// than in a `where` clause, for the same reason: elaboration means rules
/// bounding `I: DemandInterp` inherit it and never spell it. (A
/// `where Self::Value: HasTop` on the trait would *not* be elaborated — every
/// rule would have to repeat it.)
pub trait DemandInterp:
    SparseBackwardInterp + Interp<Semantics = StrongDemand, Value: HasTop>
{
    /// Raise `value`'s demand (a demanded value carries the ⊤ fact).
    fn demand(&mut self, value: impl Into<SSAValue>) -> Result<(), Self::Error> {
        self.raise_fact(value, Self::Value::top())
    }

    /// `true` iff `value` carries a non-bottom demand fact.
    fn is_demanded(&self, value: impl Into<SSAValue>) -> Result<bool, Self::Error>
    where
        Self::Value: HasBottom + PartialEq,
    {
        Ok(self.fact(value)? != Self::Value::bottom())
    }

    /// Purity-aware neededness transfer for an ordinary (frame-free)
    /// statement: demand the operands iff the statement is impure or any of
    /// its results is demanded. There is no kill — demand only rises, and SSA
    /// needs no scoping.
    fn demand_uses_if_observable<T>(&mut self, stmt: &T) -> Result<Self::Effect, Self::Error>
    where
        T: for<'a> HasArguments<'a> + for<'a> HasResults<'a> + IsPure,
        Self::Value: HasBottom + PartialEq,
    {
        if !stmt.is_pure()
            || stmt
                .results()
                .find_map(|result| match self.is_demanded(*result) {
                    Ok(false) => None,
                    demanded => Some(demanded),
                })
                .unwrap_or(Ok(false))?
        {
            for argument in stmt.arguments() {
                self.demand(*argument)?;
            }
        }
        Ok(SparseBackwardEffect::Next)
    }
}

impl<I> DemandInterp for I
where
    I: SparseBackwardInterp + Interp<Semantics = StrongDemand>,
    I::Value: HasTop,
{
}

// ===========================================================================
// Callable contexts, work items, and the driver
// ===========================================================================

/// One callable context: its callable, entry parameters, declared return
/// operands, and requested output facts. SSA facts live in its environment.
pub struct CallableContext<V> {
    pub(super) target: LinkTarget,
    /// The callable's entry parameters, read once at discovery.
    pub(super) params: Vec<SSAValue>,
    /// `outputs[i]` holds operand `i` of each declared return site; `None`
    /// until a return rule declares one.
    pub(super) outputs: Option<Vec<Vec<SSAValue>>>,
    requested: Option<Product<V>>,
}

impl<V: Clone + Lattice> CallableContext<V> {
    pub(super) fn new(target: LinkTarget, params: Vec<SSAValue>) -> Self {
        Self {
            target,
            params,
            outputs: None,
            requested: None,
        }
    }

    /// Record a return site: its operand `i` carries output `i`.
    pub(super) fn add_return(&mut self, operands: &[SSAValue]) -> Result<(), InterpreterError> {
        if let Some(requested) = &self.requested
            && requested.len() != operands.len()
        {
            return Err(InterpreterError::ProductArityMismatch {
                expected: operands.len(),
                actual: requested.len(),
            });
        }
        let Some(outputs) = &mut self.outputs else {
            self.outputs = Some(operands.iter().map(|operand| vec![*operand]).collect());
            return Ok(());
        };
        if outputs.len() != operands.len() {
            return Err(InterpreterError::ProductArityMismatch {
                expected: outputs.len(),
                actual: operands.len(),
            });
        }
        for (output, operand) in outputs.iter_mut().zip(operands) {
            if !output.contains(operand) {
                output.push(*operand);
            }
        }
        Ok(())
    }

    /// Retain requested output facts for return rules not yet visited, and
    /// route this request to already declared return operands.
    pub(super) fn route_outputs(
        &mut self,
        outputs: Product<V>,
    ) -> Result<Vec<(SSAValue, V)>, InterpreterError> {
        if let Some(requested) = &mut self.requested {
            if requested.len() != outputs.len() {
                return Err(InterpreterError::ProductArityMismatch {
                    expected: requested.len(),
                    actual: outputs.len(),
                });
            }
            for (requested, fact) in requested.iter_mut().zip(outputs.iter()) {
                requested.join_assign(fact);
            }
        } else {
            self.requested = Some(outputs.clone());
        }
        let Some(operands) = &self.outputs else {
            return Ok(Vec::new());
        };
        if operands.len() != outputs.len() {
            return Err(InterpreterError::ProductArityMismatch {
                expected: operands.len(),
                actual: outputs.len(),
            });
        }
        Ok(operands
            .iter()
            .zip(outputs)
            .flat_map(|(operands, fact)| {
                operands.iter().map(move |operand| (*operand, fact.clone()))
            })
            .collect())
    }
}

const UNDISCOVERED: InterpreterError =
    InterpreterError::Custom("demand context was never discovered");

const CALL_OUTSIDE_WORK: InterpreterError =
    InterpreterError::Custom("a call boundary was crossed outside propagation work");

/// One demand work item: rerun `Statement`'s backward rule in the context
/// whose environment is `EnvIndex`.
pub(super) type DemandWork = (EnvIndex, Statement);

/// The driver's `store` slot: the callers to rerun when a callee context's
/// parameter fact rises. This is the one dependency SSA topology does not
/// imply.
pub type DemandCallers = HashMap<(EnvIndex, SSAValue), Vec<DemandWork>>;

/// The work-item type family for the sparse backward engine. Facts live in
/// the transfer's [`EnvStore`].
pub struct SparseBackwardProfile<V, E> {
    _marker: PhantomData<fn() -> (V, E)>,
}

impl<'ir, S, V, E, A, Lk, Sem> FixpointProfile<SparseBackwardTransfer<'ir, S, V, E, A, Lk, Sem>>
    for SparseBackwardProfile<V, E>
where
    S: StageMeta,
    V: Clone + PartialEq + Lattice,
    E: From<InterpreterError>,
    A: SparseBackwardAnalysis<V>,
    Sem: SparseBackwardSemantic,
{
    type Work = DemandWork;
    type Frame = DemandFrame;
    type Completion = ();
}

/// The sparse backward driver: a [`StandardFixpointInterpreter`] over
/// [`SparseBackwardTransfer`] whose work items are statements in a context,
/// with the call-boundary callers in its `store` slot.
pub type SparseBackwardDriver<'ir, S, V, E, A, Lk = SameStageLinker, Sem = StrongDemand> =
    StandardFixpointInterpreter<
        SparseBackwardTransfer<'ir, S, V, E, A, Lk, Sem>,
        SparseBackwardProfile<V, E>,
        DemandCallers,
    >;

// ===========================================================================
// SparseBackwardTransfer — facts, metadata, and rule dispatch
// ===========================================================================

/// The transfer of the sparse backward engine and the target of rule
/// dispatch: program access, the linker, the analysis, the
/// demand facts of every context, the discovered contexts' metadata, the
/// dispatch location, and the per-rule buffers.
pub struct SparseBackwardTransfer<
    'ir,
    S: StageMeta,
    V,
    E,
    A,
    Lk = SameStageLinker,
    Sem = StrongDemand,
> where
    A: SparseBackwardAnalysis<V>,
{
    program: &'ir Program<S>,
    pub(super) linker: Lk,
    analysis: A,
    location: Option<InterpLocation>,
    /// Demand facts, one environment per selected context.
    pub(super) env: EnvStore<A::SummaryKey, SSAValue, V>,
    /// Discovered contexts, by environment.
    pub(super) contexts: HashMap<EnvIndex, CallableContext<V>>,
    /// The environment of the rule being dispatched.
    context: Option<EnvIndex>,
    /// Facts that rose since the driver last reran their dependents.
    changed: Vec<(EnvIndex, SSAValue)>,
    /// Callee contexts the current work's call rules crossed into, each with
    /// the facts on the call's results. Applied after the work completes, so
    /// discovery never re-enters rule dispatch.
    activations: Vec<(EnvIndex, LinkTarget, Product<V>)>,
    /// Responses solved before this analysis, by summary key. A call whose
    /// callee context has one takes it instead of solving the callee.
    summaries: Option<&'ir HashMap<A::SummaryKey, Product<V>>>,
    _marker: PhantomData<fn() -> (E, Sem)>,
}

/// The configuration a [`SparseBackwardTransfer`] is rebuilt from.
pub(super) struct TransferParts<'ir, S, V, A: SparseBackwardAnalysis<V>, Lk> {
    pub(super) program: &'ir Program<S>,
    pub(super) linker: Lk,
    pub(super) analysis: A,
    pub(super) summaries: Option<&'ir HashMap<A::SummaryKey, Product<V>>>,
}

impl<'ir, S: StageMeta, V, E, A, Lk, Sem> SparseBackwardTransfer<'ir, S, V, E, A, Lk, Sem>
where
    A: SparseBackwardAnalysis<V>,
{
    pub(super) fn with_parts(program: &'ir Program<S>, linker: Lk, analysis: A) -> Self {
        Self {
            program,
            linker,
            analysis,
            location: None,
            env: EnvStore::new(),
            contexts: HashMap::new(),
            context: None,
            changed: Vec::new(),
            activations: Vec::new(),
            summaries: None,
            _marker: PhantomData,
        }
    }

    pub(super) fn into_parts(self) -> TransferParts<'ir, S, V, A, Lk> {
        TransferParts {
            program: self.program,
            linker: self.linker,
            analysis: self.analysis,
            summaries: self.summaries,
        }
    }

    pub fn program(&self) -> &'ir Program<S> {
        self.program
    }

    /// Join `fact` into `value`'s demand in `env`, recording it if it rose.
    pub(super) fn raise(
        &mut self,
        env: EnvIndex,
        value: SSAValue,
        fact: &V,
    ) -> Result<(), InterpreterError>
    where
        V: Lattice + HasBottom + Clone,
    {
        if self.env.join(env, value, fact)? {
            self.changed.push((env, value));
        }
        Ok(())
    }

    fn current_context(&self) -> Result<EnvIndex, InterpreterError> {
        self.context.ok_or(InterpreterError::Custom(
            "no demand context is being dispatched",
        ))
    }
}

impl<'ir, S, V, E, A, Lk, Sem> SparseBackwardTransfer<'ir, S, V, E, A, Lk, Sem>
where
    S: StageMeta + StageQuery + InterpDispatch<Self>,
    V: Clone + PartialEq + Lattice + HasBottom,
    E: From<InterpreterError>,
    Lk: Linker<S>,
    A: SparseBackwardAnalysis<V>,
    Sem: SparseBackwardSemantic,
{
    /// Resolve a callable and select the summary key of its demand context.
    pub(super) fn select_context(
        &mut self,
        lookup_stage: CompileStage,
        callee: &Callee,
        outputs: &Product<V>,
    ) -> Result<(LinkTarget, A::SummaryKey), E> {
        let target = self.linker.resolve(self.program, lookup_stage, callee)?;
        let key = self.analysis.summary_key(target, outputs);
        Ok((target, key))
    }

    /// Allocate the environment of `key`'s context (so callers can subscribe
    /// to its parameters) and queue its activation with the requested
    /// `outputs`. Discovery stays deferred until the current work completes.
    pub(super) fn activate(
        &mut self,
        target: LinkTarget,
        key: A::SummaryKey,
        outputs: Product<V>,
    ) -> EnvIndex {
        let env = self.env.get_or_allocate(key);
        self.activations.push((env, target, outputs));
        env
    }

    /// The response solved before this analysis for `key`'s context, if any.
    pub(super) fn known_response(&self, key: &A::SummaryKey) -> Option<&'ir Product<V>> {
        self.summaries.and_then(|summaries| summaries.get(key))
    }

    /// Dispatch one statement's backward rule at `stage` in context `env`
    /// and return its effect for [`DemandFrame`] to handle.
    pub(super) fn run_statement(
        &mut self,
        env: EnvIndex,
        stage: CompileStage,
        statement: Statement,
    ) -> Result<SparseBackwardEffect<V>, E> {
        let info = self
            .program
            .stage(stage)
            .ok_or_else(|| E::from(InterpreterError::MissingStage(stage)))?;
        let location = InterpLocation {
            stage,
            statement,
            index: env,
        };
        let saved = (self.location.replace(location), self.context.replace(env));
        let result = info.dispatch_statement(statement, self);
        (self.location, self.context) = saved;
        result
    }

    /// The statements that translate `value`'s demand in `env`, as work:
    /// a statement result → its defining statement; a block argument → its
    /// owning structured statement or each indexed CFG predecessor's
    /// terminator; a graph port → the statement owning the graph boundary.
    pub(super) fn dependent_work(
        &self,
        env: EnvIndex,
        value: SSAValue,
    ) -> Result<Vec<DemandWork>, E> {
        let context = self.contexts.get(&env).ok_or(UNDISCOVERED)?;
        let stage = context.target.stage;
        let statements = match query::value_kind(self.program, stage, value)? {
            SSAKind::Result(statement, _) => vec![statement],
            SSAKind::BlockArgument(block, _) => {
                query::block_argument_predecessors(self.program, stage, block)?.into_vec()
            }
            // Callable ports propagate through registered callers. Only nested
            // graphs have an enclosing operation to re-run in this context.
            SSAKind::Port(_, i) if context.params.get(i) == Some(&value) => Vec::new(),
            SSAKind::Port(parent, _) => {
                vec![query::graph_port_owner(self.program, stage, parent)?]
            }
        };
        Ok(statements
            .into_iter()
            .map(|statement| (env, statement))
            .collect())
    }

    /// The current facts on a context's entry parameters.
    pub(super) fn param_facts(&self, env: EnvIndex, params: &[SSAValue]) -> Result<Product<V>, E> {
        params
            .iter()
            .map(|param| Ok::<V, E>(self.env.read(env, *param)?.unwrap_or_else(V::bottom)))
            .collect()
    }

    /// Callable parameters are entry block arguments or graph ports.
    fn callable_entry(&self, target: LinkTarget) -> Result<(Body, Vec<SSAValue>), E> {
        let body = target.body(self.program)?;
        let stage = target.stage;
        let params = match body {
            Body::CFG(cfg) => {
                let entry = query::cfg_entry(self.program, stage, cfg)?
                    .ok_or(InterpreterError::EmptyCFG)?;
                query::block_params(self.program, stage, entry)?
            }
            Body::Block(block) => query::block_params(self.program, stage, block)?,
            Body::DiGraph(graph) => {
                query::dispatch(self.program, stage, query::DiGraphBoundary::Ports(graph))?
            }
            Body::UnGraph(_) => query::body_values(self.program, stage, body)?.inputs,
        };
        Ok((body, params))
    }
}

impl<'ir, S, V, E, A, Lk, Sem> Interp for SparseBackwardTransfer<'ir, S, V, E, A, Lk, Sem>
where
    S: StageMeta,
    V: Clone,
    E: From<InterpreterError>,
    A: SparseBackwardAnalysis<V>,
    Sem: SparseBackwardSemantic,
{
    type Value = V;
    type Error = E;
    type Effect = SparseBackwardEffect<V>;
    type Semantics = Sem;

    fn stage(&self) -> CompileStage {
        self.location.expect("interp location not set").stage
    }

    fn statement(&self) -> Statement {
        self.location.expect("interp location not set").statement
    }

    fn index(&self) -> EnvIndex {
        self.location.expect("interp location not set").index
    }
}

impl<'ir, S, V, E, A, Lk, Sem> AbstractInterpreter
    for SparseBackwardTransfer<'ir, S, V, E, A, Lk, Sem>
where
    S: StageMeta,
    V: Clone,
    E: From<InterpreterError>,
    A: SparseBackwardAnalysis<V>,
    Sem: SparseBackwardSemantic,
{
}

impl<'ir, S, V, E, A, Lk, Sem> SparseBackwardInterp
    for SparseBackwardTransfer<'ir, S, V, E, A, Lk, Sem>
where
    S: StageMeta + StageQuery,
    V: Clone + PartialEq + Lattice + HasBottom,
    E: From<InterpreterError>,
    A: SparseBackwardAnalysis<V>,
    Sem: SparseBackwardSemantic,
{
    fn fact(&self, value: impl Into<SSAValue>) -> Result<V, E> {
        let env = self.current_context()?;
        Ok(self.env.read(env, value.into())?.unwrap_or_else(V::bottom))
    }

    fn raise_fact(&mut self, value: impl Into<SSAValue>, fact: V) -> Result<(), E> {
        let env = self.current_context()?;
        Ok(self.raise(env, value.into(), &fact)?)
    }

    fn block_params(&self, block: Block) -> Result<Vec<SSAValue>, E> {
        query::block_params(self.program, self.stage(), block).map_err(E::from)
    }

    fn terminator_args(&self, block: Block) -> Result<TerminatorArgs, E> {
        query::terminator_arguments(self.program, self.stage(), block).map_err(E::from)
    }

    fn declare_return(&mut self, operands: &[SSAValue]) -> Result<(), E> {
        let env = self.current_context()?;
        let context = self.contexts.get_mut(&env).ok_or(UNDISCOVERED)?;
        context.add_return(operands)?;
        let requested = context.requested.clone();
        if let Some(requested) = requested {
            for (operand, fact) in operands.iter().zip(requested) {
                self.raise(env, *operand, &fact)?;
            }
        }
        Ok(())
    }
}

// ===========================================================================
// Driver: call-boundary dependencies and scheduling
// ===========================================================================

impl<'ir, S, V, E, A, Lk, Sem> SparseBackwardDriver<'ir, S, V, E, A, Lk, Sem>
where
    S: StageMeta + StageQuery + InterpDispatch<SparseBackwardTransfer<'ir, S, V, E, A, Lk, Sem>>,
    V: Clone + PartialEq + Lattice + HasBottom + HasTop,
    E: From<InterpreterError>,
    Lk: Linker<S>,
    A: SparseBackwardAnalysis<V>,
    Sem: SparseBackwardSemantic,
{
    /// Record a context once and enqueue its body and structured children,
    /// skipping nested callable definitions. Only propagation executes rules.
    fn discover(&mut self, env: EnvIndex, target: LinkTarget) -> Result<(), E> {
        if let Some(context) = self.inner().contexts.get(&env) {
            if context.target != target {
                return Err(E::from(InterpreterError::Custom(
                    "demand context key selected for two call targets",
                )));
            }
            return Ok(());
        }
        let (body, params) = self.inner().callable_entry(target)?;
        let stage = target.stage;
        if let Body::UnGraph(_) = body {
            let context = CallableContext::new(target, params);
            self.inner_mut().contexts.insert(env, context);
            return self.demand_everything(env, stage, body);
        }
        let mut context = CallableContext::new(target, params);
        // A callable digraph declares one implicit return, in yield-slot order.
        if let Body::DiGraph(graph) = body {
            let yields = query::dispatch(
                self.inner().program,
                stage,
                query::DiGraphBoundary::Yields(graph),
            )?;
            context.add_return(&yields)?;
        }
        self.inner_mut().contexts.insert(env, context);

        let mut bodies = VecDeque::from([body]);
        let mut visited = HashSet::new();
        while let Some(body) = bodies.pop_front() {
            if !visited.insert(body) {
                continue;
            }
            let contents = query::body_contents(self.inner().program, stage, body)?;
            bodies.extend(contents.children);
            for statement in contents.statements {
                self.schedule_work((env, statement));
            }
        }
        Ok(())
    }

    /// Demand every value of the callable body `body` in context `env`, at
    /// any depth, without running a rule. An undirected graph says nothing
    /// about which way values flow, so this is the one sound answer for a
    /// callable with an `UnGraph` body: its parameters are all demanded, and
    /// so is everything in it. The bodies of callables nested in it are their
    /// own contexts and are not entered.
    fn demand_everything(
        &mut self,
        env: EnvIndex,
        stage: CompileStage,
        body: Body,
    ) -> Result<(), E> {
        let top = V::top();
        let params = self
            .inner()
            .contexts
            .get(&env)
            .ok_or(UNDISCOVERED)?
            .params
            .clone();
        // A rise on a parameter wakes the callers subscribed to it.
        for param in params {
            self.inner_mut().raise(env, param, &top)?;
        }
        // Nothing reads the rest: no rule in this body ever runs.
        let mut bodies = VecDeque::from([body]);
        let mut visited = HashSet::new();
        while let Some(body) = bodies.pop_front() {
            if !visited.insert(body) {
                continue;
            }
            let program = self.inner().program;
            let values = query::body_values(program, stage, body)?;
            for value in values.inputs.into_iter().chain(values.results) {
                self.inner_mut().env.join(env, value, &top)?;
            }
            bodies.extend(query::body_contents(program, stage, body)?.children);
        }
        Ok(())
    }

    /// Apply the call boundaries crossed by the work that just completed:
    /// discover each callee context if needed, then raise the call's result
    /// facts on its return operands.
    pub(super) fn apply_activations(&mut self) -> Result<(), E> {
        for (env, target, outputs) in mem::take(&mut self.inner_mut().activations) {
            self.discover(env, target)?;
            let routed = self
                .inner_mut()
                .contexts
                .get_mut(&env)
                .ok_or(UNDISCOVERED)?
                .route_outputs(outputs)?;
            for (operand, fact) in routed {
                self.inner_mut().raise(env, operand, &fact)?;
            }
        }
        Ok(())
    }

    /// Summarize a call without descending. If the callee context's response
    /// was stored before this analysis, raise it on the call's arguments.
    /// Otherwise queue the callee context, register the caller's work on each
    /// callee parameter fact, and raise the callee's current parameter facts
    /// on the call's arguments.
    pub(super) fn summarize_call(
        &mut self,
        caller_stage: CompileStage,
        call: CallEffect<V>,
    ) -> Result<(), E> {
        let (target, key) = self.inner_mut().select_context(
            call.stage.unwrap_or(caller_stage),
            &call.callee,
            &call.inputs,
        )?;
        let work = *self
            .current_work()
            .ok_or_else(|| E::from(CALL_OUTSIDE_WORK))?;
        // A response solved before this analysis is final: raise it on the
        // arguments without solving the callee or subscribing to it.
        if let Some(response) = self.inner().known_response(&key) {
            if response.len() != call.outputs.len() {
                return Err(E::from(InterpreterError::ProductArityMismatch {
                    expected: response.len(),
                    actual: call.outputs.len(),
                }));
            }
            for (argument, fact) in call.outputs.into_iter().zip(response.iter()) {
                self.inner_mut().raise(work.0, argument, fact)?;
            }
            return Ok(());
        }
        let callee = self.inner_mut().activate(target, key, call.inputs);
        // Subscribe before the first deferred discovery scan. Later visits
        // can reuse the same context's parameter list.
        let params = match self.inner().contexts.get(&callee) {
            Some(context) => context.params.clone(),
            None => self.inner().callable_entry(target)?.1,
        };
        if params.len() != call.outputs.len() {
            return Err(E::from(InterpreterError::ProductArityMismatch {
                expected: params.len(),
                actual: call.outputs.len(),
            }));
        }
        for param in &params {
            let callers = self.store_mut().entry((callee, *param)).or_default();
            if !callers.contains(&work) {
                callers.push(work);
            }
        }
        let facts = self.inner().param_facts(callee, &params)?;
        for (argument, fact) in call.outputs.into_iter().zip(facts) {
            self.inner_mut().raise(work.0, argument, &fact)?;
        }
        Ok(())
    }

    /// Rerun the dependents of every fact that changed: the statements that
    /// translate it and the callers registered on it.
    pub(super) fn wake_changed(&mut self) -> Result<(), E> {
        for (env, value) in mem::take(&mut self.inner_mut().changed) {
            for work in self.inner().dependent_work(env, value)? {
                self.schedule_work(work);
            }
            let callers = self.store().get(&(env, value)).cloned().unwrap_or_default();
            for work in callers {
                self.schedule_work(work);
            }
        }
        Ok(())
    }

    fn schedule_work(&mut self, work: DemandWork) {
        self.schedule(work);
    }
}

// ===========================================================================
// Work analysis: one work item = one statement's rule in one context
// ===========================================================================

pub(super) struct SparseBackwardWorkAnalysis;

impl<'ir, S, V, E, A, Lk, Sem>
    WorkAnalysis<SparseBackwardDriver<'ir, S, V, E, A, Lk, Sem>, DemandWork, DemandFrame, (), E>
    for SparseBackwardWorkAnalysis
where
    S: StageMeta + StageQuery + InterpDispatch<SparseBackwardTransfer<'ir, S, V, E, A, Lk, Sem>>,
    V: Clone + PartialEq + Lattice + HasBottom + HasTop,
    E: From<InterpreterError>,
    Lk: Linker<S>,
    A: SparseBackwardAnalysis<V>,
    Sem: SparseBackwardSemantic,
{
    fn entry_frame(
        &mut self,
        interp: &mut SparseBackwardDriver<'ir, S, V, E, A, Lk, Sem>,
        &(env, statement): &DemandWork,
    ) -> Result<DemandFrame, E> {
        let stage = interp
            .inner()
            .contexts
            .get(&env)
            .ok_or(UNDISCOVERED)?
            .target
            .stage;
        Ok(DemandFrame::new(env, stage, statement))
    }

    fn complete_work(
        &mut self,
        interp: &mut SparseBackwardDriver<'ir, S, V, E, A, Lk, Sem>,
        _: DemandWork,
        (): (),
    ) -> Result<(), E> {
        // Discover the contexts the work's calls crossed into before waking
        // anything, so every changed fact's context is discovered.
        interp.apply_activations()?;
        interp.wake_changed()
    }
}

// ===========================================================================
// The public engine
// ===========================================================================

/// Sparse backward demand engine (strong liveness / neededness).
///
/// Demand crosses supported calls: a demanded call result demands the
/// matching output of the callee's context, and demanded callee parameters
/// demand the matching call arguments. Facts are qualified by the callable
/// summary selected by the [`SparseBackwardAnalysis`] implementation for `A`.
///
/// `analyze` consumes the engine and returns an owned [`AnalysisResults`].
/// Each analysis is fresh: analyzing another root takes another engine.
///
/// ```ignore
/// let analyzed = SparseBackwardInterpreter::<Stage, MyValue, MyError, MyAnalysis>::new(&program)
///     .analyze(stage, callee, [requested_output])?;
/// let params = analyzed.response(analyzed.root());
/// let demand = analyzed.fact(analyzed.root(), value);
/// ```
pub struct SparseBackwardInterpreter<
    'ir,
    S: StageMeta,
    V,
    E,
    A,
    Lk = SameStageLinker,
    Sem = StrongDemand,
> where
    V: Clone + PartialEq + Lattice,
    E: From<InterpreterError>,
    A: SparseBackwardAnalysis<V>,
    Sem: SparseBackwardSemantic,
{
    pub(super) driver: SparseBackwardDriver<'ir, S, V, E, A, Lk, Sem>,
}

impl<'ir, S, V, E, A, Sem> SparseBackwardInterpreter<'ir, S, V, E, A, SameStageLinker, Sem>
where
    S: StageMeta,
    V: Clone + PartialEq + Lattice,
    E: From<InterpreterError>,
    A: SparseBackwardAnalysis<V>,
    Sem: SparseBackwardSemantic,
{
    /// Create a fresh interpreter with the default value of its analysis type.
    pub fn new(program: &'ir Program<S>) -> Self
    where
        A: Default,
    {
        Self::new_with_analysis(program, A::default())
    }

    /// Create a fresh interpreter with a configured analysis.
    pub fn new_with_analysis(program: &'ir Program<S>, analysis: A) -> Self {
        Self::from_transfer(SparseBackwardTransfer::with_parts(
            program,
            SameStageLinker,
            analysis,
        ))
    }
}

impl<'ir, S, V, E, A, Lk, Sem> SparseBackwardInterpreter<'ir, S, V, E, A, Lk, Sem>
where
    S: StageMeta,
    V: Clone + PartialEq + Lattice,
    E: From<InterpreterError>,
    A: SparseBackwardAnalysis<V>,
    Sem: SparseBackwardSemantic,
{
    fn from_transfer(transfer: SparseBackwardTransfer<'ir, S, V, E, A, Lk, Sem>) -> Self {
        Self {
            driver: StandardFixpointInterpreter::new(transfer, DemandCallers::new()),
        }
    }

    /// Replace the calling convention used for roots and calls. Resets the
    /// analysis state.
    pub fn with_linker<Lk2>(
        self,
        linker: Lk2,
    ) -> SparseBackwardInterpreter<'ir, S, V, E, A, Lk2, Sem> {
        let parts = self.driver.into_inner().into_parts();
        let mut transfer =
            SparseBackwardTransfer::with_parts(parts.program, linker, parts.analysis);
        transfer.summaries = parts.summaries;
        SparseBackwardInterpreter::from_transfer(transfer)
    }

    /// Reuse responses solved by earlier analyses: a call whose callee
    /// context's summary key is in `summaries` raises that response on its
    /// arguments instead of solving the callee. The root is always solved.
    /// Resets the analysis state.
    ///
    /// A stored response is reused for every call with the same key, so it
    /// must be the same no matter which analysis solved it. A key that names
    /// the callee and the requested outputs satisfies this. The shared key
    /// that a callee's requests fall into once its
    /// [`SummaryBudget`](crate::SummaryBudget) is used up does not: its
    /// response covers only the requests that analysis happened to send it,
    /// and reusing it for a different request can miss demand. Never store it.
    pub fn with_summaries(self, summaries: &'ir HashMap<A::SummaryKey, Product<V>>) -> Self {
        let parts = self.driver.into_inner().into_parts();
        let mut transfer =
            SparseBackwardTransfer::with_parts(parts.program, parts.linker, parts.analysis);
        transfer.summaries = Some(summaries);
        Self::from_transfer(transfer)
    }

    pub fn program(&self) -> &'ir Program<S> {
        self.driver.inner().program()
    }
}

impl<'ir, S, V, E, A, Lk, Sem> SparseBackwardInterpreter<'ir, S, V, E, A, Lk, Sem>
where
    S: StageMeta + StageQuery + InterpDispatch<SparseBackwardTransfer<'ir, S, V, E, A, Lk, Sem>>,
    V: Clone + PartialEq + Lattice + HasBottom + HasTop,
    E: From<InterpreterError>,
    Lk: Linker<S>,
    A: SparseBackwardAnalysis<V>,
    Sem: SparseBackwardSemantic,
{
    /// Resolve a stage and function by name and infer parameter facts from
    /// the supplied output facts. See [`Self::analyze`].
    pub fn analyze_by_name(
        self,
        stage_name: &str,
        function_name: &str,
        result_values: impl IntoIterator<Item = V>,
    ) -> Result<AnalysisResults<A::SummaryKey, SSAValue, V, Sem>, E> {
        let stage = self
            .program()
            .stage_by_name(stage_name)
            .ok_or_else(|| E::from(InterpreterError::MissingStageName(stage_name.into())))?;
        let function = self
            .program()
            .lookup_function_by_name(function_name)
            .ok_or_else(|| E::from(InterpreterError::MissingFunctionName(function_name.into())))?;
        self.analyze(stage, Callee::Function(function), result_values)
    }

    /// Resolve a stage-local symbol and infer parameter facts from the
    /// supplied output facts. See [`Self::analyze`].
    pub fn analyze_by_symbol(
        self,
        stage: CompileStage,
        symbol: Symbol,
        result_values: impl IntoIterator<Item = V>,
    ) -> Result<AnalysisResults<A::SummaryKey, SSAValue, V, Sem>, E> {
        self.analyze(stage, symbol.into(), result_values)
    }

    /// Infer one fact per entry parameter from output lattice values. Supply
    /// exactly one lattice value per result.
    ///
    /// Enqueue each new context's statements, retain the supplied output facts
    /// for its return rules, then drain the shared fixpoint worklist. Bottom
    /// output facts still allow intrinsic roots to contribute parameter facts.
    /// The parameter facts are the root's
    /// [`response`](crate::AnalysisResults::response); an error drops the engine.
    pub fn analyze(
        mut self,
        stage: CompileStage,
        callee: Callee,
        result_values: impl IntoIterator<Item = V>,
    ) -> Result<AnalysisResults<A::SummaryKey, SSAValue, V, Sem>, E> {
        let outputs: Product<V> = result_values.into_iter().collect();
        let (target, root) = self
            .driver
            .inner_mut()
            .select_context(stage, &callee, &outputs)?;
        self.driver
            .inner_mut()
            .activate(target, root.clone(), outputs);
        self.driver.apply_activations()?;
        self.driver.wake_changed()?;
        self.driver
            .drain_worklist(&mut SparseBackwardWorkAnalysis)?;
        // Each context's response is the facts on the entry parameters
        // recorded at discovery.
        let transfer = self.driver.inner();
        let contexts = transfer
            .contexts
            .iter()
            .map(|(&env, context)| {
                let response = transfer.param_facts(env, &context.params)?;
                Ok((env, context.target, Some(response)))
            })
            .collect::<Result<Vec<_>, E>>()?;
        let transfer = self.driver.into_inner();
        Ok(AnalysisResults::new(root, transfer.env, contexts))
    }
}
