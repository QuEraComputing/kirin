//! Acceptance tests for generic interpreter bodies (issue #667).
//!
//! Two independent axes organize concrete traversal:
//!
//! - **Body representation** — the closed `Body` vocabulary: `CFG`, `Block`,
//!   `DiGraph`, `UnGraph`. Each framework-walkable representation has one
//!   walker (`CFGFrame`/`BlockFrame`/`DiGraphFrame`); `UnGraph` traversal is
//!   a compiler-supplied call-body traversal.
//! - **Entry context** — callable (entered through `CallFrame`, which owns
//!   the callee activation) vs. nested (entered through a dialect frame
//!   pushed with `SparseForwardEffect::Push`, borrowing the current
//!   activation).
//!
//! The tests cover the composition matrix: callable CFG/Block/DiGraph bodies
//! (`CallFrame` → walker), nested DiGraph and scf Blocks (dialect frame →
//! walker), returns bubbling through dialect frames to the nearest
//! `CallFrame`, and the default callable-UnGraph refusal.
//!
//! The later sections run the *forward dataflow* engine
//! (`SparseForwardInterpreter`, instantiated at the constant-propagation
//! lattice) over the same body vocabulary: `CFG`, `Block` and `DiGraph`
//! callable bodies analyze — the last as an `Owner::Graph` walked by
//! `AbstractDiGraphFrame` — while `UnGraph` bodies and *nested* graph bodies
//! are asserted to be refused. Those sections also pin the graph owner's
//! interprocedural behaviour: calls *inside* a graph body are summarized rather
//! than descended into (so self-recursion converges), entry arguments join and
//! re-run the owner when several call sites share one key, and a directed cycle
//! is rejected identically by both engines.

use kirin::prelude::*;
use kirin_arith::{
    Arith, ArithConversionError, ArithType, ArithValue, interpreter::DivisionByZero,
};
use kirin_cmp::Cmp;
use kirin_constant::Constant;
use kirin_constprop::{ConstPropAnalysis, ConstPropValue};
use kirin_function::Lexical;
use kirin_interpreter::{
    AbstractBlockFrame, AbstractCallFrame, AbstractCompletion, AbstractDiGraphFrame, BlockFrame,
    Body, CFGFrame, CallFrame, CallRequest, Callee, Completion, ConcreteInterpreter,
    ConcreteInterpreterCore, DefaultCallBodyTraversal, DiGraphFrame, EnvIndex, ForwardEval, Frame,
    FrameEffect, FrameEngine, Interpretable, InterpreterError, SameStageLinker,
    SparseForwardEffect, SparseForwardInterp, SparseForwardInterpreter, expect_single,
};
use kirin_scf::{
    AbstractScfForFrame, AbstractScfIfFrame, ScfForFrame, ScfIfFrame, StructuredControlFlow,
};
use kirin_test_languages::GraphFunctionLanguage;

/// Total error for the test engines: the framework error plus the value
/// conversion/trap errors the languages' rules can raise.
#[derive(Debug)]
enum TestError {
    Core(InterpreterError),
    ArithConversion(ArithConversionError),
    DivisionByZero,
}

impl From<InterpreterError> for TestError {
    fn from(error: InterpreterError) -> Self {
        Self::Core(error)
    }
}
impl From<ArithConversionError> for TestError {
    fn from(error: ArithConversionError) -> Self {
        Self::ArithConversion(error)
    }
}
impl From<DivisionByZero> for TestError {
    fn from(_: DivisionByZero) -> Self {
        Self::DivisionByZero
    }
}
// `ConstPropValue: From<ArithValue>` is infallible, so the abstract engine's
// `TryFrom<ArithValue>` conversion error is uninhabited.
impl From<std::convert::Infallible> for TestError {
    fn from(never: std::convert::Infallible) -> Self {
        match never {}
    }
}

type L = StageInfo<GraphFunctionLanguage>;
type Engine<'ir> = ConcreteInterpreter<'ir, L, i64, TestError, SameStageLinker>;

fn parse(source: &str) -> Program<L> {
    let mut program: Program<L> = Program::new();
    ParseProgramText::parse(&mut program, source).expect("program parses");
    program
}

fn local_function_symbol(
    program: &Program<L>,
    stage_name: &str,
    function_name: &str,
) -> (CompileStage, Symbol) {
    let stage = program
        .stage_by_name(stage_name)
        .expect("named stage exists");
    let symbol = program
        .stage(stage)
        .expect("stage info exists")
        .symbol_table()
        .lookup(function_name)
        .expect("function name is interned in the stage-local symbol table");
    (stage, symbol)
}

fn run(program: &Program<L>, function: &str, args: &[i64]) -> Result<i64, TestError> {
    expect_single(run_product(program, function, args)?)
}

/// `run`, keeping the whole returned product — for callables that return more
/// than one value.
fn run_product(
    program: &Program<L>,
    function: &str,
    args: &[i64],
) -> Result<Product<i64>, TestError> {
    let mut interp: Engine<'_> = ConcreteInterpreter::new(program).with_linker(SameStageLinker);
    interp.call_by_name("test", function, args.iter().copied())
}

// ===========================================================================
// 1. Callable DiGraph: caller → CallFrame → DiGraphFrame.
// ===========================================================================

/// A CFG-bodied `main` calls a DiGraph-bodied callable. The `call.named`
/// statement produces a `Call` effect; the resulting `CallFrame` resolves
/// the callee, allocates its activation, and — because the callable body is
/// `Body::DiGraph` — enters a `DiGraphFrame`. The graph walks its arith
/// nodes in dependency order and completes `Finished` with its declared
/// yields, which the `CallFrame` accepts as the call's returned values and
/// writes into `main`'s result slots.
const DIGRAPH_CALLABLE_PROGRAM: &str = r#"
stage @test fn @gadd(i64, i64) -> i64;
stage @test fn @main() -> i64;

specialize @test fn @gadd(i64, i64) -> i64 digraph ^g0(%x: i64, %y: i64) {
  %s = add %x, %y -> i64;
  yield %s;
}

specialize @test fn @main() -> i64 cfg {
  ^entry() {
    %a = constant 2 -> i64;
    %b = constant 3 -> i64;
    %r = call.named @gadd(%a, %b) -> i64;
    ret %r;
  }
}
"#;

#[test]
fn cfg_main_calls_digraph_function() {
    let program = parse(DIGRAPH_CALLABLE_PROGRAM);
    assert_eq!(run(&program, "main", &[]).unwrap(), 5);
}

// ===========================================================================
// 2. Nested/pushed DiGraph: dialect operation → DiGraphFrame.
// ===========================================================================

/// A statement inside a CFG block owns a DiGraph body and enters it with
/// `SparseForwardEffect::Push` — the same way `scf.if` enters its Block
/// arms. Unlike test 1 there is **no** `CallFrame` in the chain: no callee
/// resolution happens, no function activation is allocated or freed — the
/// pushed `DiGraphFrame` runs in the *pusher's* activation, and its
/// `Finished` yields land in the pushing statement's `Push` result slots
/// rather than in call-return slots.
const NESTED_DIGRAPH_PROGRAM: &str = r#"
stage @test fn @main() -> i64;

specialize @test fn @main() -> i64 cfg {
  ^entry() {
    %a = constant 20 -> i64;
    %b = constant 22 -> i64;
    %r = graph_eval %a, %b digraph ^g0(%x: i64, %y: i64) {
      %s = add %x, %y -> i64;
      yield %s;
    } -> i64;
    ret %r;
  }
}
"#;

#[test]
fn cfg_statement_pushes_digraph_body() {
    let program = parse(NESTED_DIGRAPH_PROGRAM);
    assert_eq!(run(&program, "main", &[]).unwrap(), 42);
}

// ===========================================================================
// 3. Callable Block: caller → CallFrame → BlockFrame.
// ===========================================================================

/// A linear (single-Block) callable: the flat-instruction-list function
/// shape. `Body::Block` maps to the same
/// `BlockFrame` that walks nested structured blocks — there is no separate
/// "linear function frame"; the `CallFrame` parent is what makes this walk a
/// function body. The block exits with `Return`, which the `CallFrame`
/// validates and consumes.
const BLOCK_CALLABLE_PROGRAM: &str = r#"
stage @test fn @ladd(i64, i64) -> i64;
stage @test fn @main() -> i64;

specialize @test fn @ladd(i64, i64) -> i64 block ^body(%x: i64, %y: i64) {
  %s = add %x, %y -> i64;
  ret %s;
}

specialize @test fn @main() -> i64 cfg {
  ^entry() {
    %a = constant 40 -> i64;
    %b = constant 2 -> i64;
    %r = call.named @ladd(%a, %b) -> i64;
    ret %r;
  }
}
"#;

#[test]
fn linear_block_callable() {
    let program = parse(BLOCK_CALLABLE_PROGRAM);
    assert_eq!(run(&program, "main", &[]).unwrap(), 42);
}

// ===========================================================================
// 4. DiGraph dependency order.
// ===========================================================================

/// Graph nodes run in dependency order, not declaration order. The graph
/// branches visibly: one input port feeds two independent producers declared
/// *after* their consumer, whose results merge into the yielded node — so a
/// textual/linear walk would read unbound operands.
///
/// ```text
///   %x ──┬─▶ %c = add %x, %x ──┐
///        │                     ├─▶ %d = mul %c, %e ──▶ yield
///        └─▶ %e = add %x, %one ┘
/// ```
const DIGRAPH_TOPO_PROGRAM: &str = r#"
stage @test fn @g(i64) -> i64;
stage @test fn @main() -> i64;

specialize @test fn @g(i64) -> i64 digraph ^g0(%x: i64) {
  %d = mul %c, %e -> i64;
  %c = add %x, %x -> i64;
  %e = add %x, %one -> i64;
  %one = constant 1 -> i64;
  yield %d;
}

specialize @test fn @main() -> i64 cfg {
  ^entry() {
    %a = constant 3 -> i64;
    %r = call.named @g(%a) -> i64;
    ret %r;
  }
}
"#;

#[test]
fn digraph_runs_in_topological_order() {
    let program = parse(DIGRAPH_TOPO_PROGRAM);
    // (3 + 3) * (3 + 1) = 24 — requires running both `add`s (and the
    // constant) before the `mul` despite the textual order.
    assert_eq!(run(&program, "main", &[]).unwrap(), 24);
}

// ===========================================================================
// An scf-composed language for tests 5 and 6: structured operations enter
// nested Blocks through dialect frames (ScfIfFrame/ScfForFrame → BlockFrame).
// ===========================================================================

/// Inline language wrapping functions (CFG bodies), scf, and arithmetic.
/// Specific to this integration suite; shared test dialects live in
/// `kirin-test-languages`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint, Interpretable)]
#[kirin(builders, type = ArithType)]
enum ScfLanguage {
    #[wraps]
    Lexical(Lexical<ArithType>),
    #[wraps]
    Graph(ScfGraphDefinition),
    #[wraps]
    GraphEval(ScfGraphEval),
    #[wraps]
    Structured(StructuredControlFlow<ArithType>),
    #[wraps]
    Constant(Constant<ArithValue, ArithType>),
    #[wraps]
    Arith(Arith<ArithType>),
    #[wraps]
    Cmp(Cmp<ArithType>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
#[chumsky(format = "fn {:name}{sig} {body:callable}")]
struct ScfGraphDefinition {
    #[kirin(callable_body)]
    body: DiGraph,
    sig: Signature<ArithType>,
}

impl<I: SparseForwardInterp> Interpretable<I, ForwardEval> for ScfGraphDefinition {
    fn interpret(&self, _interp: &mut I) -> Result<I::Effect, I::Error> {
        Ok(SparseForwardEffect::Next)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
#[chumsky(format = "$graph_eval {input} {graph} -> {result:type}")]
struct ScfGraphEval {
    input: SSAValue,
    graph: DiGraph,
    result: ResultValue,
}

impl<I: SparseForwardInterp> Interpretable<I, ForwardEval> for ScfGraphEval
where
    I::Frame: ScfGraphFrame<I::Value>,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        let args = std::iter::once(interp.read(self.input)?).collect();
        Ok(SparseForwardEffect::Push {
            frame: I::Frame::graph(interp.stage(), interp.index(), self.graph, args),
            results: std::iter::once(self.result.into()).collect(),
        })
    }
}

/// Private composition root shared by the concrete configurations in this
/// integration suite. `T` changes only the callable-body traversal.
enum FrameStackItem<V, E, T = DefaultCallBodyTraversal> {
    Block(BlockFrame<V, E>),
    CFG(CFGFrame<V, E>),
    Call(CallFrame<V, T>),
    DiGraph(DiGraphFrame<V, E>),
    ScfIf(ScfIfFrame<V, E>),
    ScfFor(ScfForFrame<V, E>),
}

impl<V, E, T> From<BlockFrame<V, E>> for FrameStackItem<V, E, T> {
    fn from(frame: BlockFrame<V, E>) -> Self {
        Self::Block(frame)
    }
}

impl<V, E, T> From<CFGFrame<V, E>> for FrameStackItem<V, E, T> {
    fn from(frame: CFGFrame<V, E>) -> Self {
        Self::CFG(frame)
    }
}

impl<V, E, T> From<CallRequest<V>> for FrameStackItem<V, E, T> {
    fn from(request: CallRequest<V>) -> Self {
        Self::Call(request.into())
    }
}

impl<V, E, T> From<DiGraphFrame<V, E>> for FrameStackItem<V, E, T> {
    fn from(frame: DiGraphFrame<V, E>) -> Self {
        Self::DiGraph(frame)
    }
}

impl<V, E, T> From<ScfIfFrame<V, E>> for FrameStackItem<V, E, T> {
    fn from(frame: ScfIfFrame<V, E>) -> Self {
        Self::ScfIf(frame)
    }
}

impl<V, E, T> From<ScfForFrame<V, E>> for FrameStackItem<V, E, T> {
    fn from(frame: ScfForFrame<V, E>) -> Self {
        Self::ScfFor(frame)
    }
}

impl<I, V, E, T> Frame<I> for FrameStackItem<V, E, T>
where
    I: FrameEngine,
    BlockFrame<V, E>: Frame<I, Self, Completion = Completion<V>>,
    CFGFrame<V, E>: Frame<I, Self, Completion = Completion<V>>,
    CallFrame<V, T>: Frame<I, Self, Completion = Completion<V>>,
    DiGraphFrame<V, E>: Frame<I, Self, Completion = Completion<V>>,
    ScfIfFrame<V, E>: Frame<I, Self, Completion = Completion<V>>,
    ScfForFrame<V, E>: Frame<I, Self, Completion = Completion<V>>,
{
    type Completion = Completion<V>;

    fn step_into(self, interp: &mut I) -> Result<FrameEffect<Self, Self::Completion>, I::Error> {
        match self {
            Self::Block(frame) => Ok(frame.step_into(interp)?.map_next(Self::Block)),
            Self::CFG(frame) => Ok(frame.step_into(interp)?.map_next(Self::CFG)),
            Self::Call(frame) => Ok(frame.step_into(interp)?.map_next(Self::Call)),
            Self::DiGraph(frame) => Ok(frame.step_into(interp)?.map_next(Self::DiGraph)),
            Self::ScfIf(frame) => Ok(frame.step_into(interp)?.map_next(Self::ScfIf)),
            Self::ScfFor(frame) => Ok(frame.step_into(interp)?.map_next(Self::ScfFor)),
        }
    }

    fn resume_done_into(
        self,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Self::Completion>, I::Error> {
        match self {
            Self::Block(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::Block)),
            Self::CFG(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::CFG)),
            Self::Call(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::Call)),
            Self::DiGraph(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::DiGraph)),
            Self::ScfIf(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::ScfIf)),
            Self::ScfFor(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::ScfFor)),
        }
    }

    fn resume_into(
        self,
        completion: Self::Completion,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Self::Completion>, I::Error> {
        match self {
            Self::Block(frame) => Ok(frame.resume_into(completion, interp)?.map_next(Self::Block)),
            Self::CFG(frame) => Ok(frame.resume_into(completion, interp)?.map_next(Self::CFG)),
            Self::Call(frame) => Ok(frame.resume_into(completion, interp)?.map_next(Self::Call)),
            Self::DiGraph(frame) => Ok(frame
                .resume_into(completion, interp)?
                .map_next(Self::DiGraph)),
            Self::ScfIf(frame) => Ok(frame.resume_into(completion, interp)?.map_next(Self::ScfIf)),
            Self::ScfFor(frame) => Ok(frame
                .resume_into(completion, interp)?
                .map_next(Self::ScfFor)),
        }
    }
}

type ScfL = StageInfo<ScfLanguage>;
type ScfEngine<'ir> = ConcreteInterpreterCore<
    'ir,
    ScfL,
    i64,
    TestError,
    SameStageLinker,
    FrameStackItem<i64, TestError>,
>;

fn parse_scf(source: &str) -> Program<ScfL> {
    let mut program: Program<ScfL> = Program::new();
    ParseProgramText::parse(&mut program, source).expect("program parses");
    program
}

fn run_scf(program: &Program<ScfL>, function: &str, args: &[i64]) -> Result<i64, TestError> {
    let mut interp: ScfEngine<'_> = ConcreteInterpreterCore::new(program);
    expect_single(interp.call_by_name("test", function, args.iter().copied())?)
}

// ===========================================================================
// 5. Nested structured Block: ScfIfFrame/ScfForFrame → BlockFrame.
// ===========================================================================

/// `scf.if` picks the decided arm and pushes the framework `BlockFrame` for
/// it; the arm's `yield` surfaces as `Completion::Yielded`, which the
/// `ScfIfFrame` consumes and hands to the pusher as the operation's results.
const SCF_ABS_PROGRAM: &str = r#"
stage @test fn @abs(i64) -> i64;

specialize @test fn @abs(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %zero = constant 0 -> i64;
    %is_neg = lt %x, %zero -> i64;
    %result = if %is_neg then block ^then() {
      %negated = neg %x -> i64;
      yield %negated;
    } else block ^else() {
      yield %x;
    } -> i64;
    ret %result;
  }
}
"#;

#[test]
fn scf_if_arm_yields_to_dialect_frame() {
    let program = parse_scf(SCF_ABS_PROGRAM);
    assert_eq!(run_scf(&program, "abs", &[-7]).unwrap(), 7);
    assert_eq!(run_scf(&program, "abs", &[4]).unwrap(), 4);
}

/// `scf.for` re-pushes the framework `BlockFrame` per iteration; each
/// `Completion::Yielded` carries the loop-carried values into the next turn,
/// and loop exit completes `Finished` to the pusher.
#[test]
fn scf_for_loop_carries_yielded_values() {
    let program = parse_scf(
        r#"
stage @test fn @sum_below(i64) -> i64;

specialize @test fn @sum_below(i64) -> i64 cfg {
  ^entry(%n: i64) {
    %zero = constant 0 -> i64;
    %one = constant 1 -> i64;
    %sum = for %zero..%n step %one iter_args(%zero) do block ^body(%i: i64, %acc: i64) {
      %next = add %acc, %i -> i64;
      yield %next;
    } -> i64;
    ret %sum;
  }
}
"#,
    );
    // 0 + 1 + 2 + 3 + 4 = 10.
    assert_eq!(run_scf(&program, "sum_below", &[5]).unwrap(), 10);
    // Zero iterations: the initial carried value flows through.
    assert_eq!(run_scf(&program, "sum_below", &[0]).unwrap(), 0);
}

// ===========================================================================
// 6. Return through nested structured control.
// ===========================================================================

/// A function `Return` inside an `scf.if` arm: the arm's `BlockFrame`
/// completes `Returned`, the `ScfIfFrame` relays it (it is not a call
/// boundary), the function's `CFGFrame` relays it too, and the nearest
/// `CallFrame` consumes it — freeing the callee activation exactly once and
/// writing the caller's result slots. Execution must not continue after the
/// return: the statements below the `if` never run on the early-return path.
#[test]
fn return_bubbles_through_scf_frames_to_call_frame() {
    let program = parse_scf(
        r#"
stage @test fn @clamp0(i64) -> i64;
stage @test fn @twice(i64) -> i64;

specialize @test fn @clamp0(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %zero = constant 0 -> i64;
    %is_neg = lt %x, %zero -> i64;
    %kept = if %is_neg then block ^then() {
      ret %zero;
    } else block ^else() {
      yield %x;
    } -> i64;
    %one = constant 1 -> i64;
    %r = add %kept, %one -> i64;
    ret %r;
  }
}

specialize @test fn @twice(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = call.named @clamp0(%x) -> i64;
    %b = call.named @clamp0(%x) -> i64;
    %s = add %a, %b -> i64;
    ret %s;
  }
}
"#,
    );
    // Early return: 0, not 0 + 1 — the add after the `if` did not run.
    assert_eq!(run_scf(&program, "clamp0", &[-5]).unwrap(), 0);
    // Normal path: the arm yields, execution continues after the `if`.
    assert_eq!(run_scf(&program, "clamp0", &[5]).unwrap(), 6);
    // Two nested calls taking the early-return path in one run: each callee
    // activation is freed exactly once and the caller's activation survives,
    // otherwise the second call (or the final add) would read freed state.
    assert_eq!(run_scf(&program, "twice", &[-5]).unwrap(), 0);
    assert_eq!(run_scf(&program, "twice", &[5]).unwrap(), 12);
}

const UNGRAPH_PROGRAM: &str = r#"
stage @test fn @usq(i64, i64) -> i64;
stage @test fn @main() -> i64;

specialize @test fn @usq(i64, i64) -> i64 ungraph ^u0(%x: i64, %y: i64) {
  %s = add %x, %y -> i64;
  %t = mul %s, %s -> i64;
}

specialize @test fn @main() -> i64 cfg {
  ^entry() {
    %a = constant 2 -> i64;
    %b = constant 3 -> i64;
    %r = call.named @usq(%a, %b) -> i64;
    ret %r;
  }
}
"#;

// ===========================================================================
// 7. UnGraph without a traversal: a clear no-default-walker error.
// ===========================================================================

/// The standard frames supply no UnGraph traversal, so calling an
/// UnGraph-bodied function reports `NoDefaultWalker` instead of inventing a
/// node order.
#[test]
fn ungraph_without_traversal_reports_no_default_walker() {
    let program = parse(UNGRAPH_PROGRAM);
    let error = run(&program, "main", &[]).unwrap_err();
    assert!(
        matches!(
            error,
            TestError::Core(InterpreterError::NoDefaultWalker(Body::UnGraph(_)))
        ),
        "expected NoDefaultWalker(UnGraph), got {error:?}"
    );
}

// ===========================================================================
// 8. The same bodies under forward dataflow (abstract interpretation).
// ===========================================================================

// The tests above pin *concrete* traversal. These pin what the forward
// dataflow engine does with the same closed `Body` vocabulary, at the
// constant-propagation lattice:
//
// - `CFG`, `Block` and `DiGraph` bodies analyze. The engine translates the
//   callable body into the executable owner the worklist holds — `Body::CFG` →
//   its entry block, `Body::Block` → itself, `Body::DiGraph` → an
//   `Owner::Graph` walked by `AbstractDiGraphFrame` as one dependency-ordered
//   pass (exact for a DAG, so no intra-graph widening).
// - `UnGraph` bodies are **refused**: an undirected graph has no derivable
//   traversal order, and unlike the concrete engine there is no seam through
//   which a compiler could supply one.
// - A *nested* graph body (`graph_eval`) is also still refused, for an
//   unrelated reason: that dialect rule builds the **concrete** `DiGraphFrame`
//   directly instead of selecting one per engine the way scf does, so no
//   abstract walker can be substituted. Both refusals are asserted rather than
//   left implicit.

/// Total abstract frame for the graph language: the standard abstract
/// traversal (blocks, calls, graph bodies), plus a variant recording the
/// absence of a walker.
///
/// The language's `Interpretable` rule bounds `I::Frame: From<DiGraphFrame<..>>`
/// because its `graph_eval` variant pushes a **concrete** `DiGraphFrame`, so an
/// abstract frame type for this language must satisfy that bound even though
/// the abstract engine itself requests only abstract member frames. The
/// concrete walkers cannot be embedded here — their completion type is
/// `Completion<V>`, not `AbstractCompletion<V>` — so the conversion builds
/// `NoWalker`, which reports the gap if it is ever stepped instead of
/// silently running concrete traversal over lattice values. Giving `graph_eval`
/// a per-engine dispatch trait (as `kirin-scf` does for `scf.if`/`scf.for`)
/// would remove the need for both the bound and this variant.
enum GraphAbstractFrame<V, E> {
    Block(AbstractBlockFrame<V, E>),
    Call(AbstractCallFrame<V, E>),
    DiGraph(AbstractDiGraphFrame<V, E>),
    /// No abstract walker exists for this body kind; carries the reason.
    NoWalker(&'static str),
}

impl<V, E> From<AbstractBlockFrame<V, E>> for GraphAbstractFrame<V, E> {
    fn from(frame: AbstractBlockFrame<V, E>) -> Self {
        Self::Block(frame)
    }
}

impl<V, E> From<AbstractCallFrame<V, E>> for GraphAbstractFrame<V, E> {
    fn from(frame: AbstractCallFrame<V, E>) -> Self {
        Self::Call(frame)
    }
}

impl<V, E> From<AbstractDiGraphFrame<V, E>> for GraphAbstractFrame<V, E> {
    fn from(frame: AbstractDiGraphFrame<V, E>) -> Self {
        Self::DiGraph(frame)
    }
}

impl<V, E> From<DiGraphFrame<V, E>> for GraphAbstractFrame<V, E> {
    fn from(_: DiGraphFrame<V, E>) -> Self {
        GraphAbstractFrame::NoWalker("no abstract digraph walker")
    }
}

impl<I, V, E> Frame<I> for GraphAbstractFrame<V, E>
where
    I: FrameEngine<Error = E>,
    AbstractBlockFrame<V, E>: Frame<I, Self, Completion = AbstractCompletion<V>>,
    AbstractCallFrame<V, E>: Frame<I, Self, Completion = AbstractCompletion<V>>,
    AbstractDiGraphFrame<V, E>: Frame<I, Self, Completion = AbstractCompletion<V>>,
    E: From<InterpreterError>,
{
    type Completion = AbstractCompletion<V>;

    fn step_into(self, interp: &mut I) -> Result<FrameEffect<Self, Self::Completion>, E> {
        match self {
            Self::Block(frame) => Ok(frame.step_into(interp)?.map_next(Self::Block)),
            Self::Call(frame) => Ok(frame.step_into(interp)?.map_next(Self::Call)),
            Self::DiGraph(frame) => Ok(frame.step_into(interp)?.map_next(Self::DiGraph)),
            Self::NoWalker(reason) => Err(E::from(InterpreterError::Custom(reason))),
        }
    }

    fn resume_done_into(self, interp: &mut I) -> Result<FrameEffect<Self, Self::Completion>, E> {
        match self {
            Self::Block(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::Block)),
            Self::Call(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::Call)),
            Self::DiGraph(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::DiGraph)),
            Self::NoWalker(reason) => Err(E::from(InterpreterError::Custom(reason))),
        }
    }

    fn resume_into(
        self,
        completion: Self::Completion,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Self::Completion>, E> {
        match self {
            Self::Block(frame) => Ok(frame.resume_into(completion, interp)?.map_next(Self::Block)),
            Self::Call(frame) => Ok(frame.resume_into(completion, interp)?.map_next(Self::Call)),
            Self::DiGraph(frame) => Ok(frame
                .resume_into(completion, interp)?
                .map_next(Self::DiGraph)),
            Self::NoWalker(reason) => Err(E::from(InterpreterError::Custom(reason))),
        }
    }
}

type AbstractEngine<'ir> = SparseForwardInterpreter<
    'ir,
    L,
    TestValue,
    TestError,
    ConstPropAnalysis<i64>,
    SameStageLinker,
    GraphAbstractFrame<TestValue, TestError>,
>;

/// The value these tests run constant propagation over: the graph language
/// computes on `i64`.
type TestValue = ConstPropValue<i64>;

#[derive(kirin_interpreter::Frame)]
enum ScfAbstractFrame<V, E> {
    Block(AbstractBlockFrame<V, E>),
    Call(AbstractCallFrame<V, E>),
    DiGraph(AbstractDiGraphFrame<V, E>),
    ScfIf(AbstractScfIfFrame<V, E>),
    ScfFor(AbstractScfForFrame<V, E>),
}

trait ScfGraphFrame<V> {
    fn graph(stage: CompileStage, index: EnvIndex, graph: DiGraph, args: Product<V>) -> Self;
}

impl ScfGraphFrame<i64> for FrameStackItem<i64, TestError> {
    fn graph(stage: CompileStage, index: EnvIndex, graph: DiGraph, args: Product<i64>) -> Self {
        DiGraphFrame::new(stage, index, graph, args).into()
    }
}

impl ScfGraphFrame<TestValue> for ScfAbstractFrame<TestValue, TestError> {
    fn graph(
        stage: CompileStage,
        index: EnvIndex,
        graph: DiGraph,
        args: Product<TestValue>,
    ) -> Self {
        AbstractDiGraphFrame::new(stage, index, graph, args).into()
    }
}

#[test]
fn digraph_rejects_nested_return_in_both_engines() {
    let program = parse_scf(
        r#"
stage @test fn @branch(i64) -> i64;
stage @test fn @inline(i64) -> i64;
stage @test fn @cfg(i64) -> i64;
specialize @test fn @branch(i64) -> i64 digraph ^graph(%cond: i64) {
  %value = if %cond then block ^then() {
    %seven = constant 7 -> i64;
    ret %seven;
  } else block ^else() {
    %eleven = constant 11 -> i64;
    yield %eleven;
  } -> i64;
  yield %value;
}
specialize @test fn @inline(i64) -> i64 cfg {
  ^entry(%input: i64) {
    %result = graph_eval %input digraph ^graph(%cond: i64) {
      %value = if %cond then block ^then() {
        %seven = constant 7 -> i64;
        ret %seven;
      } else block ^else() {
        %eleven = constant 11 -> i64;
        yield %eleven;
      } -> i64;
      yield %value;
    } -> i64;
    ret %result;
  }
}
specialize @test fn @cfg(i64) -> i64 cfg {
  ^entry(%cond: i64) {
    %value = if %cond then block ^then() {
      %seven = constant 7 -> i64;
      ret %seven;
    } else block ^else() {
      %eleven = constant 11 -> i64;
      yield %eleven;
    } -> i64;
    ret %value;
  }
}
"#,
    );
    let analyze = |name, cond| {
        let engine: SparseForwardInterpreter<
            '_,
            ScfL,
            TestValue,
            TestError,
            ConstPropAnalysis<i64>,
            SameStageLinker,
            ScfAbstractFrame<TestValue, TestError>,
        > = SparseForwardInterpreter::new(&program);
        let result = engine.analyze_by_name("test", name, [ConstPropValue::Const(cond)])?;
        expect_single(result.response(result.root()).unwrap())
    };

    for name in ["branch", "inline", "cfg"] {
        assert_eq!(run_scf(&program, name, &[0]).unwrap(), 11);
        assert_eq!(analyze(name, 0).unwrap(), ConstPropValue::Const(11));
    }
    for name in ["branch", "inline"] {
        assert!(matches!(
            run_scf(&program, name, &[1]),
            Err(TestError::Core(InterpreterError::Custom(
                "return bubbled into a digraph body"
            )))
        ));
        assert!(matches!(
            analyze(name, 1),
            Err(TestError::Core(InterpreterError::Custom(
                "return bubbled into a digraph body"
            )))
        ));
    }
    assert_eq!(run_scf(&program, "cfg", &[1]).unwrap(), 7);
    assert_eq!(analyze("cfg", 1).unwrap(), ConstPropValue::Const(7));
}

/// Run constant propagation from `function` and return its inferred return
/// value at the fixpoint.
fn analyze(
    program: &Program<L>,
    function: &str,
    args: &[TestValue],
) -> Result<TestValue, TestError> {
    let analysis = AbstractEngine::new(program);
    let analyzed = analysis.analyze_by_name("test", function, args.iter().cloned())?;
    expect_single(analyzed.response(analyzed.root()).unwrap_or_default())
}

#[test]
fn concrete_symbol_entry_matches_name_and_direct_callee() {
    let program = parse(DIGRAPH_CALLABLE_PROGRAM);
    let (stage, symbol) = local_function_symbol(&program, "test", "gadd");
    assert_eq!(Callee::from(symbol), Callee::Named(symbol));

    let mut by_name: Engine<'_> = ConcreteInterpreter::new(&program);
    let by_name =
        expect_single::<i64, TestError>(by_name.call_by_name("test", "gadd", [2, 3]).unwrap())
            .unwrap();

    let mut by_symbol: Engine<'_> = ConcreteInterpreter::new(&program);
    let by_symbol =
        expect_single::<i64, TestError>(by_symbol.call_by_symbol(stage, symbol, [2, 3]).unwrap())
            .unwrap();

    let mut by_callee: Engine<'_> = ConcreteInterpreter::new(&program);
    let by_callee = expect_single::<i64, TestError>(
        by_callee
            .call(stage, Callee::Named(symbol), [2, 3])
            .unwrap(),
    )
    .unwrap();

    assert_eq!((by_name, by_symbol, by_callee), (5, 5, 5));
}

#[test]
fn sparse_forward_symbol_entry_matches_name_and_direct_callee() {
    let program = parse(DIGRAPH_CALLABLE_PROGRAM);
    let (stage, symbol) = local_function_symbol(&program, "test", "gadd");
    let args = || [ConstPropValue::Const(2), ConstPropValue::Const(3)];

    let by_name: AbstractEngine<'_> = AbstractEngine::new(&program);
    let by_name = by_name.analyze_by_name("test", "gadd", args()).unwrap();
    let by_name =
        expect_single::<TestValue, TestError>(by_name.response(by_name.root()).unwrap()).unwrap();

    let by_symbol: AbstractEngine<'_> = AbstractEngine::new(&program);
    let by_symbol = by_symbol.analyze_by_symbol(stage, symbol, args()).unwrap();
    let by_symbol =
        expect_single::<TestValue, TestError>(by_symbol.response(by_symbol.root()).unwrap())
            .unwrap();

    let by_callee: AbstractEngine<'_> = AbstractEngine::new(&program);
    let by_callee = by_callee
        .analyze(stage, Callee::Named(symbol), args())
        .unwrap();
    let by_callee =
        expect_single::<TestValue, TestError>(by_callee.response(by_callee.root()).unwrap())
            .unwrap();

    assert_eq!(by_name, ConstPropValue::Const(5));
    assert_eq!(by_symbol, by_name);
    assert_eq!(by_callee, by_name);
}

/// A CFG body whose branch condition is an *unknown* argument, so neither
/// successor can be decided: the abstract block frame explores both and joins
/// their returns. Identical arms fold to a constant; differing arms join to
/// `Top`.
const CFG_BRANCH_PROGRAM: &str = r#"
stage @test fn @same(i64) -> i64;
stage @test fn @diff(i64) -> i64;
stage @test fn @caller(i64) -> i64;

specialize @test fn @same(i64) -> i64 cfg {
  ^entry(%c: i64) {
    cond_br %c then=^t() else=^f();
  }
  ^t() {
    %a = constant 7 -> i64;
    ret %a;
  }
  ^f() {
    %b = constant 7 -> i64;
    ret %b;
  }
}

specialize @test fn @diff(i64) -> i64 cfg {
  ^entry(%c: i64) {
    cond_br %c then=^t() else=^f();
  }
  ^t() {
    %a = constant 7 -> i64;
    ret %a;
  }
  ^f() {
    %b = constant 9 -> i64;
    ret %b;
  }
}

specialize @test fn @caller(i64) -> i64 cfg {
  ^entry(%c: i64) {
    %r = call.named @same(%c) -> i64;
    %one = constant 1 -> i64;
    %s = add %r, %one -> i64;
    ret %s;
  }
}
"#;

/// `Body::CFG` under forward dataflow: the entry block is seeded, the
/// undecided `cond_br` explores both successors, and the returns are joined.
#[test]
fn abstract_cfg_body_joins_branch_arms() {
    let program = parse(CFG_BRANCH_PROGRAM);
    // Both arms return the same constant, so the join stays precise even
    // though the condition is unknown.
    assert_eq!(
        analyze(&program, "same", &[ConstPropValue::Top]).unwrap(),
        ConstPropValue::Const(7)
    );
    // Differing arms join to Top — evidence both were actually explored
    // rather than one being picked.
    assert_eq!(
        analyze(&program, "diff", &[ConstPropValue::Top]).unwrap(),
        ConstPropValue::Top
    );
}

/// The interprocedural path: a CFG-bodied caller summarizes a CFG-bodied
/// callee and folds the returned summary into its own arithmetic.
#[test]
fn abstract_cfg_body_summarizes_call() {
    let program = parse(CFG_BRANCH_PROGRAM);
    assert_eq!(
        analyze(&program, "caller", &[ConstPropValue::Top]).unwrap(),
        ConstPropValue::Const(8)
    );
}

/// `Body::Block` under forward dataflow: a single-block callable is seeded
/// directly as its own entry block (no CFG entry lookup), and is reached both
/// as an analysis root and as a summarized callee.
#[test]
fn abstract_block_body_callable() {
    let program = parse(BLOCK_CALLABLE_PROGRAM);
    assert_eq!(
        analyze(
            &program,
            "ladd",
            &[ConstPropValue::Const(40), ConstPropValue::Const(2)]
        )
        .unwrap(),
        ConstPropValue::Const(42)
    );
    // Same body, reached through a call from a CFG-bodied caller.
    assert_eq!(
        analyze(&program, "main", &[]).unwrap(),
        ConstPropValue::Const(42)
    );
    // An unknown operand propagates through the block body to Top.
    assert_eq!(
        analyze(
            &program,
            "ladd",
            &[ConstPropValue::Top, ConstPropValue::Const(2)]
        )
        .unwrap(),
        ConstPropValue::Top
    );
}

/// `Body::DiGraph` under forward dataflow: the callable graph body becomes an
/// `Owner::Graph` walked by `AbstractDiGraphFrame` — one dependency-ordered
/// pass binding the boundary ports, with the graph's declared yields becoming
/// the function's return summary. Reached both as an analysis root and as a
/// summarized callee.
#[test]
fn abstract_digraph_callable_analyzes() {
    let program = parse(DIGRAPH_CALLABLE_PROGRAM);
    assert_eq!(
        analyze(
            &program,
            "gadd",
            &[ConstPropValue::Const(2), ConstPropValue::Const(3)]
        )
        .unwrap(),
        ConstPropValue::Const(5)
    );
    // Same body, reached through a call from a CFG-bodied caller: the graph
    // owner's yields flow back as the callee's return summary.
    assert_eq!(
        analyze(&program, "main", &[]).unwrap(),
        ConstPropValue::Const(5)
    );
    // An unknown port value propagates through the graph to Top.
    assert_eq!(
        analyze(
            &program,
            "gadd",
            &[ConstPropValue::Top, ConstPropValue::Const(3)]
        )
        .unwrap(),
        ConstPropValue::Top
    );
}

/// The abstract walker uses the same dependency schedule as the concrete one:
/// this graph's nodes are declared consumer-before-producer, so a textual walk
/// would read unbound operands.
#[test]
fn abstract_digraph_follows_dependency_order() {
    let program = parse(DIGRAPH_TOPO_PROGRAM);
    // (3 + 3) * (3 + 1) = 24, matching `digraph_runs_in_topological_order`.
    assert_eq!(
        analyze(&program, "g", &[ConstPropValue::Const(3)]).unwrap(),
        ConstPropValue::Const(24)
    );
    assert_eq!(
        analyze(&program, "main", &[]).unwrap(),
        ConstPropValue::Const(24)
    );
}

/// A callable `UnGraph` body is refused on the same path. A concrete
/// call-body traversal does not apply under abstract interpretation.
#[test]
fn abstract_ungraph_callable_reports_no_default_walker() {
    let program = parse(UNGRAPH_PROGRAM);
    let error = analyze(&program, "main", &[]).unwrap_err();
    assert!(
        matches!(
            error,
            TestError::Core(InterpreterError::NoDefaultWalker(Body::UnGraph(_)))
        ),
        "expected NoDefaultWalker(UnGraph), got {error:?}"
    );
}

/// A *nested* graph body is refused too, by a different route: the statement's
/// rule pushes a walker, and the abstract frame type has none to give. The
/// callable cases above never reach a frame at all, so this is the only test
/// covering the pushed path.
#[test]
fn abstract_nested_digraph_reports_no_walker() {
    let program = parse(NESTED_DIGRAPH_PROGRAM);
    let error = analyze(&program, "main", &[]).unwrap_err();
    assert!(
        matches!(
            error,
            TestError::Core(InterpreterError::Custom("no abstract digraph walker"))
        ),
        "expected the pushed-frame walker gap, got {error:?}"
    );
}

// ===========================================================================
// 9. Calls *inside* a graph body.
// ===========================================================================

/// A digraph node that is itself a call. The dependency edge `%a → %b` runs
/// through two call results, so the graph walker must sequence the calls, and
/// each call must be routed through the engine's call protocol rather than
/// evaluated inline.
const DIGRAPH_CALLS_PROGRAM: &str = r#"
stage @test fn @inc(i64) -> i64;
stage @test fn @gcall(i64) -> i64;
stage @test fn @main() -> i64;

specialize @test fn @inc(i64) -> i64 cfg {
  ^entry(%v: i64) {
    %one = constant 1 -> i64;
    %s = add %v, %one -> i64;
    ret %s;
  }
}

specialize @test fn @gcall(i64) -> i64 digraph ^g0(%x: i64) {
  %b = call.named @inc(%a) -> i64;
  %a = call.named @inc(%x) -> i64;
  yield %b;
}

specialize @test fn @main() -> i64 cfg {
  ^entry() {
    %c = constant 5 -> i64;
    %r = call.named @gcall(%c) -> i64;
    ret %r;
  }
}
"#;

/// Concretely: the `DiGraphFrame` pushes a `CallFrame` per call node, in
/// dependency order (`%a` before `%b` despite the textual order).
#[test]
fn digraph_node_calls_run_in_dependency_order() {
    let program = parse(DIGRAPH_CALLS_PROGRAM);
    assert_eq!(run(&program, "gcall", &[5]).unwrap(), 7);
    assert_eq!(run(&program, "main", &[]).unwrap(), 7);
}

/// Abstractly the same graph must route each call through
/// `summarize_call` — an `AbstractCallFrame`, *not* the concrete `CallFrame`,
/// which would descend into the callee and bypass the interprocedural
/// protocol. This is the one arm where `AbstractDiGraphFrame` differs
/// substantively from the concrete walker.
#[test]
fn abstract_digraph_node_calls_are_summarized() {
    let program = parse(DIGRAPH_CALLS_PROGRAM);
    assert_eq!(
        analyze(&program, "gcall", &[ConstPropValue::Const(5)]).unwrap(),
        ConstPropValue::Const(7)
    );
    assert_eq!(
        analyze(&program, "main", &[]).unwrap(),
        ConstPropValue::Const(7)
    );
    // An unknown port flows through both summarized calls to Top.
    assert_eq!(
        analyze(&program, "gcall", &[ConstPropValue::Top]).unwrap(),
        ConstPropValue::Top
    );
}

/// A graph body that calls *itself*. A digraph cannot branch, so this
/// recursion has no base case and does not terminate concretely — which is
/// exactly why it is analysis-only. The self-call waits for its own return
/// summary, and the analysis converges with no return reached.
const DIGRAPH_RECURSION_PROGRAM: &str = r#"
stage @test fn @grec(i64) -> i64;

specialize @test fn @grec(i64) -> i64 digraph ^g0(%x: i64) {
  %r = call.named @grec(%x) -> i64;
  yield %r;
}
"#;

#[test]
fn abstract_digraph_self_recursion_converges() {
    let program = parse(DIGRAPH_RECURSION_PROGRAM);
    let analyzed = AbstractEngine::new(&program)
        .analyze_by_name("test", "grec", [ConstPropValue::Const(1)])
        .unwrap();
    assert!(analyzed.response(analyzed.root()).is_none());
}

// ===========================================================================
// 10. Graph-owner re-analysis: two call sites, one owner.
// ===========================================================================

/// One graph-bodied callee reached from two call sites with different
/// constants.
const DIGRAPH_TWO_CALLERS_PROGRAM: &str = r#"
stage @test fn @gdouble(i64) -> i64;
stage @test fn @twocalls() -> i64;

specialize @test fn @gdouble(i64) -> i64 digraph ^g0(%x: i64) {
  %s = add %x, %x -> i64;
  yield %s;
}

specialize @test fn @twocalls() -> i64 cfg {
  ^entry() {
    %a = constant 1 -> i64;
    %b = constant 2 -> i64;
    %p = call.named @gdouble(%a) -> i64;
    %q = call.named @gdouble(%b) -> i64;
    %s = add %p, %q -> i64;
    ret %s;
  }
}
"#;

#[test]
fn abstract_digraph_owner_keeps_distinct_summaries_within_the_budget() {
    let program = parse(DIGRAPH_TWO_CALLERS_PROGRAM);
    assert_eq!(
        analyze(&program, "twocalls", &[]).unwrap(),
        ConstPropValue::Const(6)
    );
}

#[test]
fn abstract_digraph_owner_joins_call_sites_that_overflow_the_summary_budget() {
    use std::fmt::Write as _;

    let mut calls = String::new();
    for value in 3..67 {
        writeln!(calls, "    %k{value} = constant {value} -> i64;").unwrap();
        writeln!(
            calls,
            "    %r{value} = call.named @gdouble(%k{value}) -> i64;"
        )
        .unwrap();
    }
    let source =
        DIGRAPH_TWO_CALLERS_PROGRAM.replacen("^entry() {", &format!("^entry() {{\n{calls}"), 1);
    let program = parse(&source);
    assert_eq!(
        analyze(&program, "twocalls", &[]).unwrap(),
        ConstPropValue::Top
    );
}

// ===========================================================================
// 11. Cyclic DiGraph: rejected when the walk plan is built.
// ===========================================================================

/// A digraph whose nodes depend on each other. The IR represents this happily —
/// it parses — because a `DiGraph` is not required to be acyclic.
const DIGRAPH_CYCLE_PROGRAM: &str = r#"
stage @test fn @gcycle(i64) -> i64;

specialize @test fn @gcycle(i64) -> i64 digraph ^g0(%x: i64) {
  %a = add %b, %x -> i64;
  %b = add %a, %x -> i64;
  yield %a;
}
"#;

/// Both engines reject a directed cycle, with the *same* error and from the
/// *same* place: `digraph_walk_plan` topologically sorts the nodes, and a
/// cyclic graph has no topological order. So the rejection is a property of the
/// walk plan (shared by the concrete and abstract walkers), not of the IR and
/// not of either engine.
///
/// Supporting cyclic graph bodies is therefore not an extension of the current
/// walkers: it needs a schedule that is not a toposort plus a fixpoint *inside*
/// the graph, which in turn needs a finer unit of re-analysis than
/// `Owner::Graph`'s single exact pass.
#[test]
fn cyclic_digraph_is_rejected_by_both_engines() {
    let program = parse(DIGRAPH_CYCLE_PROGRAM);

    let concrete = run(&program, "gcycle", &[1]).unwrap_err();
    assert!(
        matches!(
            concrete,
            TestError::Core(InterpreterError::GraphHasCycle(_))
        ),
        "expected GraphHasCycle concretely, got {concrete:?}"
    );

    let abstract_ = analyze(&program, "gcycle", &[ConstPropValue::Const(1)]).unwrap_err();
    assert!(
        matches!(
            abstract_,
            TestError::Core(InterpreterError::GraphHasCycle(_))
        ),
        "expected GraphHasCycle abstractly, got {abstract_:?}"
    );
}

// ===========================================================================
// 12. Multi-yield graphs and boundary arity.
// ===========================================================================

/// A graph yielding **two** values into a two-result call site.
///
/// The signature declares one type per returned value (`-> i64, i64`). Engines
/// do not read it: the product arity that matters at runtime is the graph's
/// `yield` list versus the call statement's result slots.
const DIGRAPH_MULTIYIELD_PROGRAM: &str = r#"
stage @test fn @gpair(i64) -> i64, i64;
stage @test fn @main() -> i64;

specialize @test fn @gpair(i64) -> i64, i64 {
  digraph ^g0(%x: i64) {
    %a = add %x, %x -> i64;
    %b = mul %x, %x -> i64;
    yield %a, %b;
  }
}

specialize @test fn @main() -> i64 {
  ^entry() {
    %c = constant 3 -> i64;
    %p, %q = call.named @gpair(%c) -> i64, i64;
    %s = add %p, %q -> i64;
    ret %s;
  }
}
"#;

/// Yield order is result-slot order: `%p` gets the first yield, `%q` the
/// second. Asserting the product directly (rather than only their sum) pins
/// that mapping.
#[test]
fn digraph_yields_multiple_values() {
    let program = parse(DIGRAPH_MULTIYIELD_PROGRAM);
    let values: Vec<i64> = run_product(&program, "gpair", &[3])
        .unwrap()
        .iter()
        .copied()
        .collect();
    // 3 + 3 = 6 and 3 * 3 = 9, in yield order.
    assert_eq!(values, vec![6, 9]);
    // Both land in the caller's two result slots: 6 + 9.
    assert_eq!(run(&program, "main", &[]).unwrap(), 15);
}

/// The abstract walker collects the same product, so a multi-result callee's
/// return summary carries both slots.
#[test]
fn abstract_digraph_yields_multiple_values() {
    let program = parse(DIGRAPH_MULTIYIELD_PROGRAM);
    assert_eq!(
        analyze(&program, "main", &[]).unwrap(),
        ConstPropValue::Const(15)
    );
}

/// A graph whose boundary ports outnumber the call's arguments. Nothing earlier
/// in the program cross-checks the declared signature against the port list, so
/// the graph walkers arity-check when binding the ports — the same check, and
/// the same error, in both engines.
const DIGRAPH_PORT_ARITY_PROGRAM: &str = r#"
stage @test fn @g2(i64) -> i64;
stage @test fn @main() -> i64;

specialize @test fn @g2(i64) -> i64 digraph ^g0(%x: i64, %y: i64) {
  %s = add %x, %y -> i64;
  yield %s;
}

specialize @test fn @main() -> i64 cfg {
  ^entry() {
    %c = constant 3 -> i64;
    %r = call.named @g2(%c) -> i64;
    ret %r;
  }
}
"#;

#[test]
fn digraph_port_arity_mismatch_is_reported() {
    let program = parse(DIGRAPH_PORT_ARITY_PROGRAM);

    let concrete = run(&program, "main", &[]).unwrap_err();
    assert!(
        matches!(
            concrete,
            TestError::Core(InterpreterError::ProductArityMismatch {
                expected: 2,
                actual: 1
            })
        ),
        "expected a port arity mismatch concretely, got {concrete:?}"
    );

    let abstract_ = analyze(&program, "main", &[]).unwrap_err();
    assert!(
        matches!(
            abstract_,
            TestError::Core(InterpreterError::ProductArityMismatch {
                expected: 2,
                actual: 1
            })
        ),
        "expected a port arity mismatch abstractly, got {abstract_:?}"
    );
}
