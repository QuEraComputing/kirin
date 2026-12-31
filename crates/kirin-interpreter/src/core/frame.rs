//! Shared frame protocol plus the engine capabilities frames require.
//!
//! [`Frame`], [`FrameEngine`], [`FrameEffect`], and [`drive_frames`] are
//! direction-neutral. Forward engines add the capability traits below.
//!
//! # Three levels of "engine"
//!
//! The word means something different at each level, so the names are kept
//! distinct:
//!
//! - **[`drive_frames`]** is the *frame-stack driver* — the loop. Nothing else
//!   is a "driver"; the concrete objects named `ForwardDriver` /
//!   `DenseBackwardDriver` are fixpoint-driver structs, not capability traits.
//! - **[`FrameEngine`]** is the minimal engine contract the generic frame stack
//!   needs: a total `Error` type, and nothing more.
//! - the **component traits** below are narrowly scoped services an interpreter
//!   engine supplies *to individual frames*, and the two **umbrellas**
//!   ([`ForwardFrameEngine`], [`ForwardDataflowFrameEngine`]) name the full
//!   capability set for a whole standard frame universe. [`Env`] is the
//!   exception that lives elsewhere ([`env`](super::env)), next to the [`EnvStore`]
//!   container it operates on.
//!
//! # The capability model
//!
//! Capabilities are split by **what one frame needs**, not by what one engine
//! happens to provide. Each trait is the requirement of a specific kind of
//! traversal, so a frame's bound documents exactly which engine operations it
//! can reach — and an engine that implements only some of them still runs the
//! frames it can support.
//!
//! | trait | capability | consumed by |
//! |---|---|---|
//! | [`StatementDispatch`] | dispatch a statement to its dialect rule | every executing frame |
//! | [`Env`] | read/write one fact at an [`Anchor`](Env::Anchor) in an activation | every frame that touches storage |
//! | [`SSABinding`] | positional binding into SSA slots (`: Env<Anchor = SSAValue>`) | [`CallFrame`](crate::CallFrame), block/graph walkers |
//! | [`BlockQueries`] | read-only structural queries for walking one block | [`BlockFrame`](crate::BlockFrame), [`AbstractBlockFrame`](crate::AbstractBlockFrame), dialect block walkers |
//! | [`CFGQueries`] | find a CFG's entry block (`: BlockQueries`) | [`CFGFrame`](crate::CFGFrame) |
//! | [`DiGraphQueries`] | schedule a digraph body | [`DiGraphFrame`](crate::DiGraphFrame) |
//! | [`CallServices`] | activation lifetime + callable discovery | [`CallFrame`](crate::CallFrame), *with* [`SSABinding`] |
//!
//! [`Env`] is *using* an activation — one read, one write, at whichever anchor
//! family the engine attaches facts to. Binding a *list* of values to SSA slots
//! is only meaningful for an SSA-anchored engine, so it lives on the
//! blanket-implemented [`SSABinding`] instead of narrowing [`Env`] itself.
//! Creating and retiring an activation is the call boundary's business, so
//! `alloc_env`/`free_env` sit on [`CallServices`] next to
//! `resolve_callee`/`discover_body`.
//! The two are **siblings on [`Interp`]**, neither a supertrait of the other, so
//! a frame that only reads and writes never claims a lifecycle it does not
//! exercise, and the abstract dataflow engine stays free of a call convention it
//! never performs. A frame needing both spells both: `CallFrame` is
//! `I: CallServices + Env<Anchor = SSAValue>`.
//!
//! The `*Queries` traits are exactly that: **read-only**. The one operation that
//! needs both a query and a write — binding a block's parameters to incoming
//! actuals — lives on the crate-private `BlockBinding` extension instead of
//! hiding inside [`BlockQueries`], so no query trait's name conceals a store
//! mutation.
//!
//! [`StatementDispatch`] is the engine side of dialect dispatch, and is easy to
//! confuse with [`InterpDispatch`](crate::InterpDispatch) — they face opposite
//! directions. `InterpDispatch<I>` is implemented by a **stage/language** to
//! route a statement to the right dialect rule. `StatementDispatch` is
//! implemented by the **engine** and is what a *frame* calls: it stashes the
//! current location (`stage`/`statement`/`index`) so the rule can read it back
//! through [`Interp`], then delegates to `InterpDispatch`.
//!
//! Two umbrellas compose the components for the two *engine families*. A total
//! frame enum belongs on an umbrella — a universe's engine must support the
//! union of all its variants — while a member frame names only its components:
//!
//! - [`ForwardFrameEngine`] — the full concrete surface: all five components,
//!   blanket-implemented.
//! - [`ForwardDataflowFrameEngine`] — abstract dataflow: the traversal
//!   components abstract execution *shares*, plus merge/summarization. It does
//!   **not** inherit [`CallServices`] or [`CFGQueries`], because an abstract
//!   engine summarizes calls rather than entering them.

use kirin_ir::{Block, CFG, CompileStage, Product, SSAValue, Statement};

use crate::{
    Body, CallEffect, Callee, Env, EnvIndex, FrameStack, Interp, InterpreterError, LinkTarget,
    SSABinding,
};

/// Structural effect a [`Frame`] returns to the engine driver loop.
///
/// `P` is the current frame's own next/parent state; `F` is the configured
/// representation of a child frame. A reusable member frame returns itself for
/// `Continue` and as the suspended parent of `Push`. A private composition root
/// maps that member into the configured stack-item type.
pub enum FrameEffect<P, C, F = P> {
    /// Keep running the current frame.
    Continue(P),
    /// Suspend `parent` and run `child` first.
    Push { parent: P, child: F },
    /// This frame finished with no payload; its parent's
    /// [`Frame::resume_done_into`] is called.
    Done,
    /// This frame produced a completion `C`; its parent's
    /// [`Frame::resume_into`] is called (or, at the root, the run finishes with
    /// `C`).
    Complete(C),
}

impl<P, C, F> FrameEffect<P, C, F> {
    /// Map a reusable frame's next state into its stack-item representation.
    /// The child is already expressed in the configured stack-item type.
    pub fn map_next<P2>(self, map_next: impl FnOnce(P) -> P2) -> FrameEffect<P2, C, F> {
        match self {
            FrameEffect::Continue(next) => FrameEffect::Continue(map_next(next)),
            FrameEffect::Push { parent, child } => FrameEffect::Push {
                parent: map_next(parent),
                child,
            },
            FrameEffect::Done => FrameEffect::Done,
            FrameEffect::Complete(completion) => FrameEffect::Complete(completion),
        }
    }
}

/// Minimal capability a [`Frame`] stack needs from the engine driving it.
pub trait FrameEngine {
    /// The total error type produced while stepping frames.
    type Error;
}

impl<T: Interp> FrameEngine for T {
    type Error = <T as Interp>::Error;
}

/// A resumable interpreter continuation.
///
/// Every method consumes `self` and returns the next structural move as one
/// [`FrameEffect`]. The resumed parent is always `Self`; `F` is the configured
/// representation of a child frame. By default `F = Self`; a heterogeneous
/// composition instead uses its private stack-item type as `F`.
///
/// The closed `FrameStackItem` enum is an implementation detail that also
/// implements this protocol: it dispatches to a member frame and maps that
/// member's `FrameEffect<Self, C, FrameStackItem>` into
/// `FrameEffect<FrameStackItem, C, FrameStackItem>`. It is not a second kind of
/// frame protocol.
///
/// [`drive_frames`] requires the stack element `F` to use itself as its child
/// representation,
/// because every value placed on that homogeneous stack has type `F`.
pub trait Frame<I: FrameEngine, F = Self>: Sized {
    /// The completion payload this frame family bubbles to parents/root.
    type Completion;

    /// Do this frame's next unit of work.
    fn step_into(self, interp: &mut I) -> Result<FrameEffect<Self, Self::Completion, F>, I::Error>;

    /// A pushed child finished with no payload.
    fn resume_done_into(
        self,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Self::Completion, F>, I::Error>;

    /// A pushed child finished with a completion payload.
    fn resume_into(
        self,
        completion: Self::Completion,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Self::Completion, F>, I::Error>;
}

/// Run a caller-owned stack of frames until the root completes.
///
/// The stack must already contain a frame. Every return leaves the stack
/// empty: a successful run consumes it, and an error drops the failed run's
/// unconsumed continuations, so a reused stack never resumes a stale parent.
/// The shipped engines keep a `Vec<F>`; a hand-written engine may pass any
/// [`FrameStack`] with the same LIFO semantics.
pub fn drive_frames<I, F>(
    engine: &mut I,
    frames: &mut impl FrameStack<Item = F>,
) -> Result<F::Completion, I::Error>
where
    I: FrameEngine,
    I::Error: From<InterpreterError>,
    F: Frame<I, F>,
{
    let mut run = || -> Result<F::Completion, I::Error> {
        loop {
            let frame = frames
                .pop_frame()
                .ok_or_else(|| I::Error::from(InterpreterError::EmptyFrameStack))?;
            let mut effect = frame.step_into(engine)?;
            loop {
                match effect {
                    FrameEffect::Continue(frame) => {
                        frames.push_frame(frame);
                        break;
                    }
                    FrameEffect::Push { parent, child } => {
                        frames.push_frame(parent);
                        frames.push_frame(child);
                        break;
                    }
                    FrameEffect::Done => {
                        let parent = frames
                            .pop_frame()
                            .ok_or_else(|| I::Error::from(InterpreterError::EmptyFrameStack))?;
                        effect = parent.resume_done_into(engine)?;
                    }
                    FrameEffect::Complete(completion) => match frames.pop_frame() {
                        Some(parent) => {
                            effect = parent.resume_into(completion, engine)?;
                        }
                        None => return Ok(completion),
                    },
                }
            }
        }
    };
    let result = run();
    if result.is_err() {
        while frames.pop_frame().is_some() {}
    }
    result
}

/// Engine capability for dispatching a statement to its dialect rule.
///
/// The one capability *every* frame that executes statements needs, and the only
/// one shared by concrete execution and abstract dataflow.
///
/// Not to be confused with [`InterpDispatch`](crate::InterpDispatch), which
/// faces the other way: a *stage/language* implements `InterpDispatch` to route
/// a statement to its dialect rule, while an *engine* implements
/// `StatementDispatch` to expose location-aware dispatch to frames.
pub trait StatementDispatch: Interp {
    /// Dispatch one statement to its dialect [`Interpretable`](crate::Interpretable)
    /// rule, producing this engine's [`Effect`](Interp::Effect) (a
    /// [`SparseForwardEffect`](crate::SparseForwardEffect) for the value engines).
    ///
    /// The engine stashes `stage`/`statement`/`index` as its current location
    /// first, so the rule can read it back through [`Interp`].
    fn run_statement(
        &mut self,
        stage: CompileStage,
        statement: Statement,
        index: EnvIndex,
    ) -> Result<Self::Effect, Self::Error>;
}

/// Read-only structural queries needed to traverse a single [`Block`].
///
/// The requirement of [`BlockFrame`](crate::BlockFrame), its internal
/// `BlockCursor`, and every frame that steps through a block's statements.
///
/// **Read-only by construction**: only [`Interp`] is required, not [`Env`], so
/// nothing on this trait can touch SSA storage. Entering a block also *binds*
/// its parameters, which needs a write — that operation lives on the
/// crate-private `BlockBinding` extension (bounded `Env + BlockQueries`)
/// rather than here, so this name cannot hide a store mutation. Engine-internal
/// callers wanting the same queries outside a frame use
/// [`StageQuery`](crate::StageQuery).
pub trait BlockQueries: Interp {
    fn block_params(&self, stage: CompileStage, block: Block)
    -> Result<Vec<SSAValue>, Self::Error>;
    fn first_statement(
        &self,
        stage: CompileStage,
        block: Block,
    ) -> Result<Option<Statement>, Self::Error>;
    fn next_statement(
        &self,
        stage: CompileStage,
        block: Block,
        after: Statement,
    ) -> Result<Option<Statement>, Self::Error>;
}

/// Structural queries needed to enter and traverse a [`CFG`].
///
/// Extends [`BlockQueries`] because walking a CFG *is* walking its blocks and
/// following jumps between them; `cfg_entry` only adds finding where to start.
pub trait CFGQueries: BlockQueries {
    fn cfg_entry(&self, stage: CompileStage, cfg: CFG) -> Result<Option<Block>, Self::Error>;
}

/// Crate-private block-entry binding: the one operation that needs a
/// [`BlockQueries`] read *and* an [`Env`] write.
///
/// Deliberately not on [`BlockQueries`] (whose name promises read-only) and
/// deliberately not public: it is frame-internal mechanics, blanket-implemented
/// for every engine with both capabilities, so a frame that binds a block entry
/// spells its requirement honestly as `Env<Anchor = SSAValue> + BlockQueries`.
/// It builds on [`SSABinding`] rather than [`Env`] directly, because a block's
/// parameters are SSA slots.
pub(crate) trait BlockBinding: SSABinding + BlockQueries {
    /// Positionally bind a block's parameters to incoming actuals in `index`,
    /// checking arity.
    fn bind_block_args(
        &mut self,
        stage: CompileStage,
        index: EnvIndex,
        block: Block,
        args: &Product<Self::Value>,
    ) -> Result<(), Self::Error> {
        let params = self.block_params(stage, block)?;
        if params.len() != args.len() {
            return Err(Self::Error::from(InterpreterError::BlockArityMismatch {
                block,
                expected: params.len(),
                actual: args.len(),
            }));
        }
        for (param, value) in params.into_iter().zip(args.iter().cloned()) {
            self.env_write(index, param, value)?;
        }
        Ok(())
    }
}

impl<T: SSABinding + BlockQueries> BlockBinding for T {}

/// Structural/scheduling queries needed to traverse a
/// [`DiGraph`](kirin_ir::DiGraph) body.
///
/// Split out from the block/CFG queries because a digraph walk shares none of
/// their mechanics: there are no blocks, no jumps, and no entry block — only a
/// dependency order.
pub trait DiGraphQueries: Interp {
    /// The default walk plan of a digraph body (ports, toposorted nodes,
    /// yields). Errors on cyclic digraphs.
    ///
    /// Digraph bodies are opt-in: an engine that never walks one inherits this
    /// rejection rather than inventing a schedule, the same way the default
    /// [`CallBodyTraversal`](crate::CallBodyTraversal) rejects a callable
    /// `UnGraph` without a compiler-supplied policy.
    fn digraph_walk_plan(
        &self,
        stage: CompileStage,
        graph: kirin_ir::DiGraph,
    ) -> Result<crate::GraphWalkPlan, Self::Error> {
        let _ = stage;
        Err(Self::Error::from(InterpreterError::NoDefaultWalker(
            Body::DiGraph(graph),
        )))
    }
}

/// Engine services a call boundary needs beyond *using* an activation:
/// creating and retiring one, and discovering the callee's body.
///
/// A **sibling** of [`Env`], not a subtrait of it. The two answer
/// different questions — "what does an access to this activation mean?" versus
/// "where do activations come from, and whose body am I entering?" — so neither
/// silently drags the other in, and each frame states exactly which it
/// consumes. [`CallFrame`](crate::CallFrame) consumes both, and says so:
/// `I: CallServices + Env<Anchor = SSAValue>`. A frame that only reads and writes
/// (`ScfForFrame`, `BlockCursor::write_child_results`) names [`Env`]
/// alone and claims no lifecycle it never exercises.
///
/// `alloc_env` and `free_env` do stay together: the standard `CallFrame`
/// consumes them as a pair, and their pairing is a safety property — an
/// `alloc_env` without its matching `free_env` is a leak, a second `free_env` a
/// double free. Splitting *those* would let an engine offer half a lifecycle.
/// [`resolve_callee`](Self::resolve_callee) and
/// [`discover_body`](Self::discover_body) are the linker-plus-target-stage body
/// discovery protocol; they carry no value product, and their mechanism lives
/// in [`linker`](super::linker) — selecting identity is the
/// [`Linker`](crate::Linker)'s job, reading structure is IR's.
///
/// **[`CallFrame`](crate::CallFrame) still owns the calling convention** — the
/// order of operations, which completions are legal, and freeing the activation
/// exactly once. This trait only supplies the primitives it calls.
///
/// Linking selects a target; discovery reads its body from the authoritative
/// specialization record without storing a redundant target/body pair.
/// Built-in engines delegate discovery to [`LinkTarget::body`]; custom
/// implementations must preserve the same lookup contract. The trait does not
/// enforce that relationship. [`CallFrame`](crate::CallFrame) reaches the IR
/// through these services without needing direct program access.
///
/// Notably *not* required by abstract dataflow: forward abstract interpretation
/// summarizes a call instead of descending into it, so
/// [`ForwardDataflowFrameEngine`] requires [`Env`] and not this trait.
pub trait CallServices: Interp {
    /// Allocate a fresh SSA activation record.
    fn alloc_env(&mut self) -> EnvIndex;
    /// Free an activation record.
    fn free_env(&mut self, index: EnvIndex) -> Result<(), Self::Error>;
    /// Resolve a callee to the stage and specialization selected by the linker.
    fn resolve_callee(
        &self,
        lookup_stage: CompileStage,
        callee: &Callee,
    ) -> Result<LinkTarget, Self::Error>;
    /// Discover `target`'s value-independent callable body in its own stage.
    /// Implementations must read the target specialization's authoritative
    /// definition, preserving the lookup and error behavior of [`LinkTarget::body`].
    fn discover_body(&self, target: &LinkTarget) -> Result<Body, Self::Error>;
}

/// An interpreter engine capable of running the complete standard **concrete**
/// forward-frame universe.
///
/// This is an umbrella, not a definition — it adds no methods and is
/// [blanket-implemented](#impl-ForwardFrameEngine-for-T) for any engine
/// providing the five components. Use it at the *composition* level, where the
/// engine driving a configured `FrameStackItem` enum must support the union of
/// all its variants.
/// Individual member frames should bound only the components they use, so a
/// partial engine can still run them.
///
/// [`Env`] and [`CallServices`] are both listed because they are
/// independent siblings: the standard concrete universe both *uses* activations
/// (every walker) and *creates* them (`CallFrame`), and neither trait implies
/// the other. The env is pinned to `Anchor = SSAValue`: every walker in this
/// universe binds block parameters and result slots, so the umbrella would not
/// actually cover its variants with a free anchor.
pub trait ForwardFrameEngine:
    StatementDispatch + Env<Anchor = SSAValue> + CFGQueries + DiGraphQueries + CallServices
{
}

impl<T> ForwardFrameEngine for T where
    T: StatementDispatch + Env<Anchor = SSAValue> + CFGQueries + DiGraphQueries + CallServices
{
}

/// An interpreter engine capable of running the standard **forward abstract**
/// frame universe: the traversal capabilities it shares with concrete execution,
/// plus merge/summarization.
///
/// It extends [`Env`] + [`StatementDispatch`] + [`BlockQueries`] +
/// [`DiGraphQueries`] — the traversal it genuinely shares — and **deliberately
/// not** [`CallServices`] or [`CFGQueries`]. An abstract engine does not descend
/// into a callee (it [summarizes](Self::summarize_call) the call), so requiring
/// it to expose activation allocation, activation cleanup, and
/// `resolve_callee`/`discover_body` would be demanding a call convention it
/// never performs. `cfg_entry` is likewise absent: the forward abstract engine
/// reaches a callable body's entry unit through the fixpoint driver, which
/// turns it into an `(EnvIndex, Body)` work item, not by asking a frame to
/// enter a CFG. A frame that
/// *does* want either capability can name it in addition — see the
/// abstract-body-traversal follow-up.
///
/// Implemented by [`SparseForwardInterpreter`](crate::SparseForwardInterpreter).
/// The standard abstract frames are generic over
/// `I: ForwardDataflowFrameEngine`, so a custom forward-dataflow frame can drive
/// any engine providing these capabilities.
///
/// The interprocedural protocol stays **atomic in the engine**: `summarize_call`
/// performs the whole call-summarization step (resolve, key, join arguments into
/// the callee entry, record the caller — *including same-key self-recursion* —
/// and read the callee's current return or `bottom`), so a
/// custom frame cannot reorder it and break soundness. Frames only decide
/// *traversal*: which frame to step next.
pub trait ForwardDataflowFrameEngine:
    Env<Anchor = SSAValue> + StatementDispatch + BlockQueries + DiGraphQueries
{
    /// Combine `incoming` into `current` at a merge point via the analysis
    /// [`WideningStrategy`](crate::WideningStrategy) (join vs. widen by `visits`).
    fn analysis_merge(
        &self,
        current: &Product<Self::Value>,
        incoming: &Product<Self::Value>,
        visits: usize,
    ) -> Result<Product<Self::Value>, Self::Error>;

    /// Fold a `Return` product into the function-evaluation return accumulator.
    fn contribute_return(&mut self, values: Product<Self::Value>) -> Result<(), Self::Error>;

    /// Summarize a call atomically (the engine's interprocedural protocol):
    /// resolve, key, join arguments into the callee entry, record the caller
    /// (including self), and write the callee's current return summary (or
    /// per-slot `bottom` until it converges) into `env`.
    fn summarize_call(
        &mut self,
        stage: CompileStage,
        call: CallEffect<Self::Value>,
        index: EnvIndex,
    ) -> Result<(), Self::Error>;

    /// The per-fixpoint iteration cap (divergence guard).
    fn max_iterations(&self) -> usize;
}
