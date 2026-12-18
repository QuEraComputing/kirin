# Interpreter Framework

The interpreter framework (`kirin-interpreter`) supports concrete execution
and lattice-based abstract interpretation over the same dialect semantics,
including analyses that cross language boundaries in multi-stage programs.

The working plan for removing the remaining abstract/dense total-frame
injection dependencies, together with the deferred concrete facade/core API
questions, is
[`remaining-frame-composition-migration-plan.md`](remaining-frame-composition-migration-plan.md).

The design is organized as a **two-persona contract**:

- **Dialect authors** describe what each statement *means*, once, in a small
  fixed vocabulary — `Interpretable<I, ForwardEval>`/`SparseForwardInterp`/`SparseForwardEffect`,
  receiving the engine directly and selecting semantics by a compile-time semantic
  marker. There is no framework
  "scope": a statement whose operation owns structured control runs a
  sub-computation by *pushing a frame the dialect owns* (`SparseForwardEffect::Push`),
  built per-engine through a small dialect dispatch capability. Ordinary
  (non-control) dialects never push frames at all.
- **Compiler authors** compose languages into programs and *select*
  components: an engine, a value domain, an error type, and a linker. When they
  need more control, the same compiler-author surface also includes opt-in
  traversal components: a private concrete continuation composition behind a
  language-owned wrapper over `ConcreteInterpreterCore` and custom forward-dataflow
  frames. Analysis authors define summary identity through `SparseForwardAnalysis`.
  Entry merging uses `WideningStrategy`. A language that uses a structured-control
  dialect explicitly lists the framework and dialect continuations that may
  coexist in its private frame-stack-item enum. Ordinary dialects never name
  that enum.

Every derive macro is named after the trait it implements
(`#[derive(Interpretable)]` → `trait Interpretable`), so learning the derive
is learning the trait.

## Dialect-author surface

Everything is exported from `kirin_interpreter::dialect`.

### `Interp` and `Interpretable<I, Semantics>` — statement semantics

```rust
pub trait Interp: Sized {               // the engine-side driver — ANALYSIS-AGNOSTIC
    type Value: Clone;                  // the value domain
    type Error: From<InterpreterError>; // the total error
    type Effect;                        // analysis-specific per-statement effect
    type Semantics: SemanticKey;        // compile-time semantic key (ForwardEval, ...)
    fn stage(&self) -> CompileStage;    // the current statement's location, set by the engine
    fn statement(&self) -> Statement;   //   before each dispatch and read back by rules
    fn index(&self) -> EnvIndex;        //   (the SSA activation)
}

// The engine's capability for *using* an environment. `EnvStore<K, A, V>` is the
// storage container underneath; activation lifetime is on `CallServices`.
// Anchor-generic: `SSAValue` for the sparse shapes, `ProgramPoint` for the dense
// ones. The access interface names no anchor family.
pub trait Env: Interp {
    type Anchor: LatticeAnchor;
    fn env_read(&self, EnvIndex, Self::Anchor) -> Result<Self::Value, Self::Error>;
    fn env_write(&mut self, EnvIndex, Self::Anchor, Self::Value) -> Result<(), Self::Error>;
}

// SSA-shaped positional binding, split out and blanket-implemented so `Env`
// itself stays anchor-generic and no dense engine is asked for it.
pub trait SSABinding: Env<Anchor = SSAValue> {
    fn bind_values(..) -> Result<(), Self::Error>;  // default, writes via env_write
}
impl<T: Env<Anchor = SSAValue>> SSABinding for T {}
```

```rust
// The single dialect trait — specialized on the engine `I` and a compile-time
// semantic key `Semantics` (NOT a runtime context object, NOT a solver shape).
pub trait Interpretable<I: Interp, Semantics>: Dialect {
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error>;
}
```

A rule receives the engine `interp: &mut I` directly. Forward rules bound
`I: SparseForwardInterp`, which provides the read/write helpers — `read`,
`read_many`, `write`, `write_results` — as **default methods** that operate on the
engine's current activation (`interp.index()`) and delegate to the engine's
[`Env`] storage access. So a forward rule calls `interp.read(..)` / `interp.write(..)`
directly. There is **no** `ValueContext`/`ForwardCtx` object: the engine *is* the
context.

`ForwardEval` is a pure compile-time **semantic key** — never instantiated — that
declares its solver shape (`SemanticKey::Shape = SparseForwardShape`; shapes name
mechanics only and are never dispatch tags) —
that selects *which* semantics an impl describes. It names *forward evaluation*
(read operands, compute a semantic/lattice value, write results), so one mode
covers concrete execution, constant propagation, and interval analysis — they
differ only in the value domain, not the rule shape. It is deliberately not
`ForwardValue`: a future forward **type inference** mode also attaches facts to
SSA values but should expose a different rule API, so the name reflects the
evaluation semantics rather than "operates on values". A forward statement rule
is `impl<I: SparseForwardInterp, ..> Interpretable<I, ForwardEval> for Op`: it
reads/writes through `interp.read`/`interp.write` and returns `I::Effect`
(= `SparseForwardEffect`). The backward analyses follow the same shape with
their own markers, engine traits, and effects — the impls coexist on the same
dialect type because the `Semantics` parameter distinguishes them (no coherence
conflict):

- `StrongDemand` (on `SparseBackwardShape`) — engine surface split in two:
  the shape-generic `SparseBackwardInterp` (`fact`/`raise_fact`/`effect`, the
  block-topology queries, and the callable-boundary mechanic
  `declare_return`) serves any sparse-backward key, and
  `DemandInterp` (pinned to `StrongDemand` via its supertrait) adds the demand
  vocabulary. `raise_fact` takes the lattice element to merge, so the shape
  moves facts without inspecting them; ⊤ is `demand`'s business, and `HasTop`
  rides on `DemandInterp`'s supertrait so rules never spell it. Rules bind `DemandInterp`: read converged facts (`is_demanded`),
  raise demands (`demand`, which joins at once), and end with
  `SparseBackwardEffect::Next`; ordinary dialects are the one-liner
  `interp.demand_uses_if_observable(self)` (purity-aware neededness via `IsPure`).
  Rules stay context-blind: the engine qualifies every read and local
  contribution with the callable context of the work dispatching the rule.
  The function dialect owns the call-boundary semantics: `ret` declares
  operand `i` as output `i` (`declare_return`), and a call with a demanded result
  returns `SparseBackwardEffect::Call` carrying its result facts and argument
  slots; the engine crosses the call and maps the callee's parameter facts onto
  those arguments (see [Interprocedural demand](#interprocedural-demand)).
- `ClassicLiveness` (on `DenseBackwardShape`) — likewise split: the
  shape-generic `DenseBackwardInterp` (`insert_fact`/`remove_fact` point-state
  mechanics) serves any dense-backward key, and `ClassicLivenessInterp` adds
  liveness's spellings. Rules bind `ClassicLivenessInterp`: `gen_live`/
  `kill_def`; ordinary dialects (and calls — purity is irrelevant to dense
  sets) are `interp.gen_uses_kill_defs(self)`; CFG terminators name their edges
  (`Edges`, in `DenseBackwardEffect`), structured dialects push dense frames
  (`Push`).

The engines/transfers are generic over the semantic key with the canonical
default (`SparseForwardTransfer<..., Sem = ForwardEval>`,
`SparseBackwardInterpreter<..., Sem = StrongDemand>`,
`DenseBackwardInterpreter<..., Sem = ClassicLiveness>`; `Sem` bounded by the
shape's *family* trait, e.g. `SparseForwardSemantic`), so a downstream key
reuses an engine by instantiating `Sem` — and `InterpDispatch<I>` always
dispatches `I::Semantics`, so a stage can never be paired with a foreign
key's rules.

Future sibling modes (not yet implemented) each get their own marker + engine
trait the same way, e.g. `ForwardType` (forward type inference) or
a key on `DenseForwardShape` (typestate); two keys may also share an existing
shape without colliding.

`Interp` is the interpreter/analysis **driver**: it exposes the value domain, the
error type, the per-statement effect, the semantic key `Semantics`, and the current
statement location (`stage()`/`statement()`/`index()`). The engine stashes the
location before dispatching each statement rule (`run_statement`) and
restores it afterward, so a rule can read it back without a separate context
object. A rule produces `I::Effect` — the **analysis-specific** effect algebra —
not a single universal enum. Forward rules bound `I: SparseForwardInterp`, the
flavor of `Interp` whose `Semantics = ForwardEval` and `Effect = SparseForwardEffect<I::Value,
I::Frame>`, so they build and return `SparseForwardEffect` values (which are `I::Effect`).
For concrete execution, `I::Frame` is the private frame-stack-item type. A
structured dialect obtains a stack item through narrow generic conversions
without naming its type or variants; ordinary dialects never mention it. A
separate total request vocabulary was prototyped and tabled until the backward
engines clarify whether request and stored-continuation states need to differ
across engine families. Dialect rules constrain only:

- the value domain, with plain Rust bounds — `I::Value: Add<Output = I::Value>`
  (kirin-arith), `I::Value: BranchCondition` (kirin-cf), `I::Value:
  ForLoopValue` (kirin-scf);
- error lifting — `I::Error: From<DivisionByZero>`.

Because the impl is generic over the value domain, **one transfer rule serves
both execution and analysis**: `kirin-arith`'s `Add` rule computes `3 + 5`
under `ConcreteInterpreter<.., i64, ..>` and folds `Const(3) + Const(5)`
under constant propagation, with no analysis-specific code in the dialect.

`SparseForwardInterp` is the **forward engine** trait: it requires
`Env<Anchor = SSAValue>` (the sparse-forward shape *is* SSA-anchored) and a
`SparseForwardSemantic` key, and exposes the SSA read/write helpers as **default
methods**, hiding environment indices and locations: `interp.read(ssa)`,
`interp.write(result, value)`, `interp.read_many(&values)`,
`interp.write_results(&results, product)`. They delegate to the engine's [`Env`]
storage access (`env_read`/`env_write`) at the engine's current activation
(`interp.index()`). A structured dialect calls its own dispatch capability
(e.g. `interp.scf_if_frame(..)`) to build the frame it pushes (see SCF below).
The backward engine traits chose their own helper APIs and effects the same way
— per-value facts for `SparseBackwardInterp` (with `DemandInterp` sugar),
point states for `DenseBackwardInterp` (with `ClassicLivenessInterp` sugar) —
without adding variants to `SparseForwardEffect`.

A dialect whose semantics are not modeled yet can use the **conservative
fallback** `interp.conservative_fallback(self)`: each result is ⊥ if any operand
is ⊥, and ⊤ otherwise. ⊤ is always sound. ⊥ is sound only when the value
domain's ⊥ denotes no concrete value (unreached), because a ⊥ operand then means
no run reaches the statement. `HasBottom` promises only a least element, so a
domain whose ⊥ is a reachable value must not use the fallback (see [Abstract
Domain Requirements][domain-requirements]). The method requires
`I: AbstractInterpreter` and a value with `HasTop + HasBottom + PartialEq`, so a
language whose rule uses it does not compile under `ConcreteInterpreter`, and no
fake value appears at run time. The fallback occupies the statement's one
`ForwardEval` rule: concrete semantics replace it rather than sit beside it. It
never walks a body or takes an edge, so it returns
`InterpreterError::UnsupportedFallback` for terminators and for statements with
successors or bodies. A call passes those checks, because its callee is a symbol
rather than an owned body, but the fallback never analyzes the callee, whose
facts would then read as never called; a statement that transfers control to
another callable needs its own rule. When ⊤ is the exact answer (for example, a
runtime-only handle), that answer belongs to the value domain's operation, not
to this fallback.

[domain-requirements]: ../formalism/type-system-and-abstract-interpretation.md#iv3-abstract-domain-requirements

### `SparseForwardEffect` — the forward control algebra

This is the `Effect` for the *forward* mode (`SparseForwardInterp::Effect`). It is **one
algebra among potential several**: a future analysis defines its own `I::Effect`
rather than adding variants here.

```rust
pub enum SparseForwardEffect<V, F> {
    Next,                                          // atomic statement done
    Jump(Edge<V>),                                 // decided CFG transfer
    Branch(Vec<Edge<V>>),                          // undecided CFG transfer
    Call(CallEffect<V>),                           // function invocation (resolved by the linker)
    Yield(Product<V>),                             // terminate the innermost body block
    Return(Product<V>),                            // return from the enclosing function
    Push { frame: F, results: Product<SSAValue> }, // run a dialect-owned frame; bind its finish values
}
```

`F` is the engine's configured child representation: current heterogeneous
configurations instantiate it as their stack-item type. The frame-free variants
don't name it, so ordinary dialects never see it; only a dialect whose operations
own structured traversal builds `Push` (through `SparseForwardInterp::Frame`). The pushed
`frame` is whatever traversal the dialect decided on — there is no framework-owned
"scope", and no framework "explore alternatives" effect (a dialect frame that
needs to explore several bodies pushes them one at a time and joins itself).

`Branch` encodes the concrete/abstract split *in the value domain* for cf-style
CFG transfers: a dialect asks the value (`BranchCondition::is_truthy() ->
Option<bool>`) and emits `Jump` when decided, `Branch` when not. Concrete engines
reject `Branch` (`IndeterminateBranch`); the abstract CFG frame explores every
edge and joins. Control dialects pass the same `Option<bool>` to their own frame
(see SCF below). Dialects therefore have exactly one `Interpretable` impl and no
knowledge of which engine is running.

### Structured control flow — dialect-owned frames

The framework has no "scope" type. A dialect whose operation owns structured
traversal builds a **frame it owns** (per-engine, through a small dialect
dispatch capability) and returns it as `SparseForwardEffect::Push { frame, results }`.
SCF has two such operations:

- **`scf.if`** → `kirin_scf::ScfIfFrame` (concrete) / `AbstractScfIfFrame`
  (abstract), built via `ScfIfDispatch::scf_if_frame(.., decided)`. The rule
  reads the condition value and hands the `Option<bool>` decision to the frame;
  the **frame** picks the arm (concrete; undecided is `IndeterminateBranch`) or
  explores both arms and **joins** their finish results (abstract). It walks each
  arm by pushing the framework `BlockFrame`/`AbstractBlockFrame` building block,
  consumes the arm's `Completion::Yielded` values, and relays a bubbled
  `Completion::Returned` unchanged toward the nearest `CallFrame`.

- **`scf.for`** → `ScfForFrame` / `AbstractScfForFrame`, built via
  `ScfForDispatch`. The frame pushes a body frame each iteration, advances the
  induction variable on each yield, and decides repeat/finish in the value
  domain. The **loop-carried fixpoint lives in the abstract loop frame**: it
  joins (then widens) the entry state across iterations until stable,
  accumulating finish values across exits — so `scf.for` over a lattice
  converges, with no framework "scope hook".

The framework `BlockFrame`/`AbstractBlockFrame` (single-block body walkers,
surfacing `Yield` to their parent) are reusable **building blocks**, not
framework-owned structured semantics: the SCF frames build them to walk a
chosen body, but the structured *decision* and result binding stay in the SCF
frame. A language that
uses SCF includes `ScfIfFrame`/`ScfForFrame` in its private concrete
frame-stack-item enum;
concrete SCF construction crosses the engine boundary through
`ScfIfDispatch`/`ScfForDispatch` and requires only `From<Scf*Frame>` on the
child type. The SCF frame never names the language's stack-item type or constructs one
of its variants. The abstract equivalents use the same narrow
`From<AbstractScf*Frame>` boundary; `ToyAbstractFrame` owns those conversions
and exhaustive dispatch. Future structured dialects would follow the same
ownership rule; only the existing SCF operations are implemented.

### `HasCallableBody` — IR-level callable-body discovery

```rust
// kirin-ir: independent of an interpreter, signature type, and value domain.
pub trait HasCallableBody {
    fn callable_body(&self) -> Option<Body>;
}
```

`Body` is the IR-owned sum of `Block`, `CFG`, `DiGraph`, and `UnGraph` handles.
Dialect definitions retain their precise field types. `#[derive(Dialect)]`
always generates `HasCallableBody`: a direct definition marks zero or one field
with `#[kirin(callable_body)]`; zero markers returns `None`. Multiple marked
fields, unsupported types, and marked `Option`/`Vec` fields are derive errors.
Every `#[wraps]` variant delegates automatically, including through nested
language enums. Merely owning a body does not make an operation callable.

```rust
#[derive(Clone, Debug, PartialEq, Dialect)]
#[kirin(type = T)]
struct Function<T: CompileTimeValue> {
    #[kirin(callable_body)]
    body: CFG,
    sig: Signature<T>,
}
```

Follow `HasSignature` as a derive-code-generation precedent, not as a shared
semantic abstraction. A `Lambda` exposes a body without a stored signature;
an external declaration can have a signature without a Kirin body. Body
queries need no dialect type parameter. Manual `Dialect` implementations add
`HasCallableBody` when used in this query path; it is not a `Dialect`
supertrait.

Concrete execution and forward analysis retain their own argument products
and bind them after discovery. Backward analyses manufacture no placeholder
product. The common query reports `NotCallable` with the actual definition
statement when the operation has no marked body.

Every engine root follows the same validated prefix:

```text
lookup stage + Callee
    -> Linker::resolve
    -> LinkTarget { stage, specialization }
    -> LinkTarget::body: target-stage IR query
       (specialization -> definition -> callable_body())
    -> engine-specific boundary initialization
```

The boundary input is intentionally not unified: concrete calls and forward
abstract analysis accept values, while the current backward roots accept only
`(stage, Callee)` until their analysis-specific boundary policies are added.
Dense backward `analyze` returns the resolved `LinkTarget` that qualifies its
facts; sparse backward `analyze` returns the root's parameter facts.

## Compiler-author surface

Everything is exported from `kirin_interpreter::engine`. Compiler authors
usually write zero framework-trait impls:

1. **Language enums** — the same `#[wraps]` enums used for parsing/printing,
   with `Interpretable` added to the derive list. Their existing `Dialect`
   derive delegates callable-body discovery to the marked leaf definitions.
2. **Stage enum** — add `#[derive(InterpDispatch)]` next to `StageMeta` and
   `ParseDispatch`. Single-language programs (`Program<StageInfo<L>>`) get a
   blanket impl.
3. **Value and error types** — plain Rust: a value type with the operator
   impls the dialects need, an error enum with `From` impls for
   `InterpreterError` and the dialect errors in use.
4. **Engine + linker** — components selected by value:

```rust
let mut interp = ConcreteInterpreter::<Stage, i64, ToyError>::new(&program)
    .with_linker(CrossStageLinker);
let result = expect_single(interp.call_by_name("source", "main", [3, 5])?)?;

let analysis = ConstProp::<Stage, ToyError>::new(&program)
    .with_linker(CrossStageLinker);
let (ret, analysis) = analysis.analyze_by_name("source", "abs", [Const(7)])?;
let value = expect_single(ret)?;
```

The analysis engines (sparse forward, sparse backward, dense backward) take
`self` in `analyze`/`analyze_by_name`/`analyze_by_symbol` and return the engine
beside the result on success. An error drops the engine, so a failed
analysis's partial state can never be resumed or queried: callers build a new
engine. The concrete interpreter keeps `&mut self` entry points.

### Borrowing state for concrete execution

A compiler may own a run-specific evaluator even if another crate defines
the dialect `L`. Implement `ConcreteRules<L>` on the evaluator and pass it by
mutable reference. The program may hold `StageInfo<L>` directly or use an
enum implementing `HasStageInfo<L>`.

```rust
let mut interp = ConcreteInterpreter::new(&program).with_rules(&mut rules);
let result = interp.call_by_name("test", "main", [3])?;
```

When the evaluator supports multiple dialects, specify
`.with_rules::<L, _, _>(&mut rules)`. Calling a stage of another dialect
returns `InterpreterError::MissingStageInfo` before the body executes.
Each adapter borrows the whole program and uses the selected stage's
symbols, definitions, and SSA values.

This selects a concrete statement adapter in place of the standard
`InterpDispatch` path. It borrows each operation and reads its operands
into a `Product`. The evaluator returns `ConcreteStep::Values` for ordinary
SSA results or `ConcreteStep::Return` for a block return. Graph frames
continue to read declared yields. This API uses the same-stage linker.
Use the standard dialect implementation for shared abstract semantics,
CFG branches and custom linkers.

To suspend a rule across a call, implement `ConcreteRules<L, K>` with a
continuation type `K` and emit `ConcreteStep::Call { symbol, args, continuation }`.
A `RuleCall` frame enters the callee body through the same call boundary
as `CallFrame`. It remembers the caller's activation and statement across
repeated calls. After the callee returns, `resume` can transform its product,
request another call or return from the caller. By default `resume` forwards
the product unchanged. The rule binds its final values directly at the
original statement, using the same arity check as an immediate result,
then signals `Done` to the body walker. Both
nested and repeated calls run on the existing frame stack. The
[tests](../../../tests/concrete_rules.rs) exercise a borrowed counter,
two graph calls from one block instruction and deep recursion.

The same-stage rule evaluator remembers the last successful lookup by
stage and symbol while borrowing an immutable program. It retains only the
link target. Every invocation still reads the body and creates a fresh
activation. Custom linkers and ordinary calls continue to resolve each request.

### Linkers: calling conventions as components

```rust
pub trait Linker<S: StageMeta> {
    fn resolve(&self, program: &Program<S>, lookup_stage: CompileStage, callee: &Callee)
        -> Result<LinkTarget, InterpreterError>;
}

pub struct LinkTarget {
    pub stage: CompileStage,
    pub specialization: SpecializedFunction,
}

impl LinkTarget {
    // Discovery: look the definition up in `stage`, then project its body.
    pub fn body<S: StageQuery>(
        &self,
        program: &Program<S>,
    ) -> Result<Body, InterpreterError>;
}
```

A linker resolves `Callee::{Named, Function, Staged, Specialized}` to a
`(stage, specialization)` target. It is a *field of the engine*, never
a trait the user implements on the engine type — this is a deliberate
coherence rule: policies must be swappable without newtype-cloning a driver.

- `SameStageLinker` (default): resolve within the lookup stage.
- `CrossStageLinker`: prefer a live specialization at the lookup stage,
  otherwise any stage that has one.

The input and selected stage have the same `CompileStage` type but distinct
roles. If `linear` is declared in `source` and implemented only in `lowered`,
cross-stage resolution can accept `lookup_stage = source` and return
`target.stage = lowered`. Fetching that target stage retrieves its IR storage;
it does not resolve the callee again or perform lowering.

`SpecializedFunctionInfo` authoritatively owns the definition statement.
`LinkTarget` carries no copied definition, so custom linkers cannot pair a
specialization with a contradictory definition. The shared, engine-independent
query reads the specialization record, statement, and marked body in the
selected stage. Missing records produce errors instead of panics. Default
linkers also check specialization presence before accepting a candidate stage,
including for an already specialized callee; removing the copied definition
must not remove this validation.

Discovery is a getter on the target that reads the specialization's
authoritative definition on demand. Removing the combined result eliminates
a redundant target/body representation. The target remains the analysis
context/summary identity, and the body selects the IR to traverse.

Two getters sit at different layers. `HasCallableBody::callable_body` projects
a body from an *already available* dialect operation. `LinkTarget::body` looks
that operation up first — specialization record, then its definition statement —
and only then projects; every lookup failure (missing stage, specialization
record, or statement) belongs to this layer and is invisible to the projection.

Engines holding a program call `LinkTarget::body` directly. `CallFrame` cannot:
it reaches the IR only through the engine, so `CallServices` exposes
`resolve_callee` (identity) and `discover_body` (discovery) as two methods
rather than one returning a pair.

Built-in `CallServices::discover_body` implementations delegate to
`LinkTarget::body`. Custom implementations must preserve that lookup and its
error behavior; the trait does not make mismatched target/body results
unrepresentable.

Discovery does not decide whether an engine supports the representation: an
undirected body can be discovered successfully and subsequently rejected with
`NoDefaultWalker` by the engine's traversal policy. It also does not bind
arguments or seed backward exits.

Because the linker is shared by all engines, cross-language *analysis* is the
same one-line choice as cross-language *execution*: the abstract engine calls
the linker at `SparseForwardEffect::Call`, and the analysis lattice flows through
`Product<V>` function summaries regardless of which language the callee
belongs to.

## Engines

The fixpoint driver uses `WorkAnalysis` callbacks to construct a work item's
entry frame and process its completion. The adapters
`SparseForwardWorkAnalysis`, `SparseBackwardWorkAnalysis`, and
`DenseBackwardWorkAnalysis` supply these operations for their respective
engines. They do not select statement rules: `Interp::Semantics` remains the
`SemanticKey` used for that dispatch. Solver parameters named `analysis` and
their generic type `Analysis` refer to these callbacks.

The driver holds the worklist and one engine-chosen side store (each engine's
dependency map). An engine schedules dependents itself when a fact rises.
`solve_many` seeds the worklist, including single-root runs via a one-element
iterator; `drain_worklist` pops and analyses work items until it is empty.
Widening stays in the forward engine's analysis policy; the shared driver has
no phase or strategy state.

### `ConcreteInterpreter` and `ConcreteInterpreterCore`

`ConcreteInterpreter<'ir, S, V, E, Lk>` is the public, framework-default
interpreter. It hides the concrete stack representation and supports the
standard `Block`, `CFG`, `Call`, and `DiGraph` continuations.

`ConcreteInterpreterCore<'ir, S, V, E, Lk, F>` is the reusable mechanism for a
language that owns additional continuations. Its single composition parameter
`F` is the homogeneous private frame-stack-item type. Such a language keeps `F` private
and exposes its own domain-level wrapper; reusable members remain generic over
`F` and require only the narrow `From<Child>` conversions they use.

The core is a generic **frame-stack driver**: it pops the top stack item, calls
`Frame::step_into`, and applies the returned `FrameEffect` (`Continue` / `Push`
/ `Done` / `Complete`) — it owns *no* traversal logic itself. Traversal lives in
member frames, organized along two independent axes:

- **Body representation** (the closed `Body` vocabulary — an intentional IR
  design decision): each framework-walkable representation has one
  *representation walker* owning traversal mechanics only — `CFGFrame`
  (multi-block, follows `Jump`, rejects an undecided `Branch`), `BlockFrame`
  (one linear block; `Jump`/`Branch` are errors), and `DiGraphFrame`
  (dependency-ordered DAG walk collecting the declared yields). `UnGraph` has
  **no default walker**: an undirected graph has no inherent execution order,
  so callable-UnGraph traversal is a compiler-supplied
  `CallBodyTraversal`; the default returns `NoDefaultWalker`.
- **Entry context**: the same walker serves a *callable* body (entered
  through `CallFrame`) and a *nested structured-operation* body (entered
  through a dialect frame); analysis work items are the abstract engines' third
  context. Walkers never know their role — they surface exits through the
  completion protocol (`Completion::Returned` for a function `Return`,
  `Completion::Yielded` for a structured `Yield`, `Completion::Finished` for
  natural completion such as a digraph's output yields) and the parent frame
  decides what each means.

`CallFrame` is the **call boundary**: it resolves the callee, allocates the
callee activation, selects the entry walker for the closed `Body` variant,
validates the completion kind (`Returned`, or a graph's natural `Finished`;
a structured `Yielded` is an error), frees the callee activation exactly
once, and delivers the values — into the caller's result slots, or as the
run's result for a root call (`ConcreteInterpreter::call` pushes a
`CallFrame::root`, so root and nested calls share one boundary
implementation). Representation walkers never free activations; a `Returned`
bubbles through dialect frames to the nearest `CallFrame`.

The default concrete stack stores each member in a box so the stack slot
and child frame carried by a push stay small even for large values or
continuations. Each new member allocates once. The consuming frame protocol
moves the member out of its box. A `Continue` or `Push` fills the same box
with the next state or suspended parent. Completion and errors release the
allocation. Custom frame compositions still choose their own storage.

The framework's default `FrameStackItem` enum is private. It enumerates the concrete
continuations that can coexist on the stack, supplies narrow conversions for
new children, and exhaustively dispatches member effects. A structured dialect
therefore converts its own frame into the opaque child type, while `BlockFrame`,
`CFGFrame`, `DiGraphFrame`, and `CallFrame` remain unaware of the language that
composed them. See [Custom traversal and policies](#custom-traversal-and-policies).

### `SparseForwardInterpreter<'ir, S, V, E, A, Lk, F = StandardAbstractFrame<..>>`

The **forward dataflow** engine — a lattice-based forward abstract interpreter,
and one *specialization* of the shared framework in the forward direction (it sets
`Effect = SparseForwardEffect` and `Semantics = ForwardEval`, stores SSA activations in
an `EnvStore` container, and drives forward frames). The name
`AbstractInterpreter` is reserved for the shared trait implemented by
lattice-valued abstract engines. `SparseForwardInterpreter` is the forward
engine; `SparseBackwardInterpreter` (per-SSA demand / strong liveness) and
`DenseBackwardInterpreter` (classic per-point liveness) are the backward
specializations — each with its own fact store, effect, and engine-capability
capability, reusing the same framework (fixpoint driver + `*Transfer` inner
`Interp`) and also implementing `AbstractInterpreter`.

Interprocedural fixpoint analyzer over a lattice `V: Widen + Lattice +
HasBottom`. Reads of unbound SSA values yield the lattice's bottom fact. Like the
concrete engine, it is a generic **frame-stack driver**: the total abstract
frame type `F` (default `StandardAbstractFrame`) owns the traversal — CFG block
worklist, branch exploration, scope fixpoints, and call summarization — and the
engine just runs the stack (`run_frames`). A custom `F`
([Custom traversal and policies](#custom-traversal-and-policies))
customizes/observes abstract traversal without forking the engine. The
analysis `A: SparseForwardAnalysis<V>` defines summary identity. Entry merging
uses its `WideningStrategy` implementation. The engine owns the interprocedural
protocol, including the summary tables and caller dependencies. It runs three
nested fixpoints:

- **CFG**: each function-body CFG is a block worklist; block parameters
  merge across incoming edges. Constprop joins the first three merges and
  widens on later visits.
- **Pushed loop frames**: a dialect loop frame (e.g. `scf.for`'s
  `AbstractScfForFrame`) re-runs its body with joined/widened entry arguments
  until stable — `scf.for` loops converge. The fixpoint is the dialect frame's,
  using the engine's `analysis_merge`.
- **Functions**: each resolved call target is summarized under a key chosen by
  the analysis, with an entry/return `Product<V>` summary. Calls join arguments
  into the callee's entry (enqueueing it on change) and read its current return
  summary (`bottom` until it converges); return-summary changes re-enqueue
  recorded callers — *including same-key (self-)recursion*, so a recursive
  function's rising return propagates back to its own call site (without this,
  recursion sees only the base case). Recursion converges by monotone iteration
  from `bottom`.

`kirin-constprop` supplies the `ConstPropValue` lattice and the
`ConstPropAnalysis` definition. The `ConstProp` entry point binds both to the
sparse-forward solver.

### `SparseBackwardInterpreter<'ir, S, V, E, A, Lk, Sem = StrongDemand>`

#### Interprocedural demand

The sparse backward engine keys facts by `(EnvIndex, SSAValue)`: demand on a
local SSA value in the environment of callable context `K`. Its one worklist
holds `(EnvIndex, Statement)` work items: rerun one statement's rule in one
context. The analysis type `A: SparseBackwardAnalysis<V>` defines summary
identity from the resolved `LinkTarget` and the `Product<V>` of requested
output facts. Public entry points collect the supplied iterator into that
product.

`DemandAnalysis` uses `DemandSummaryKey` and `SummaryBudget` to admit up to 64
distinct output requests per target by default. Later unadmitted requests
merge into one shared summary. To override the limit, pass
`OutputDemandAnalysis::with_budget(limit)` to `DemandAnalysis::new_with_analysis`.
Admitted requests retain their keys, and parameter-to-caller dependencies
remain registered as a caller's request changes. An analysis must select stable
keys from a bounded space, with each key identifying one callable. Facts live
in the transfer's `EnvStore`, one environment per selected context, and merge
with `EnvStore::join`. The driver holds the worklist and the call-boundary
callers. Selecting a context allocates its environment at once, so a caller can
register on its parameters before the
deferred discovery scan runs. The per-context metadata (target, entry
parameters read from the IR at discovery, and the return operands per output)
lives on the transfer, keyed by `EnvIndex`.
Each context also retains joined output requests so return rules visited later
receive them. SSA facts remain in `EnvStore`.
Rules dispatch on the transfer, as forward and dense rules do. Work carries its
context, so
the frame dispatching a rule supplies the context that rule's reads and local
contributions are qualified with — there is no global analysis scope.

When a fact rises, the driver reruns the statements that translate it:

| Location | Work when its fact rises |
|---|---|
| result | the defining statement's rule |
| block argument | the owning structured statement, or each CFG predecessor's terminator |
| nested graph port | the graph's owning statement |
| callable graph port | the registered callers of this parameter |

A requested output is not a location: demand on output `i` merges directly
into operand `i` of every return site of the context.
A callable `DiGraph` binds parameters in port order and declares its yields
as one implicit return during discovery. Repeated yields join demand on the
same SSA value. No execution schedule is needed for this analysis.

The call protocol, for a call in context `C` with a demanded result:

```text
C.result[i] demanded ──Call effect──▶ D.ret_operand[i] (every return site)
      ▲                                                    │ ...
      └──── C.argument[j] ◀──engine── D.param[j] (dependency) ◀───┘
```

1. The call rule reads its result facts; with none demanded it returns
   (ignored and zero-result calls never activate callees — demandedness only,
   no effect preservation).
2. Otherwise it returns `SparseBackwardEffect::Call` with its result facts
   and argument slots. The caller's `DemandFrame` matches it, as the forward
   block frame matches `SparseForwardEffect::Call`, and summarizes the call
   without descending (`summarize_call`): it resolves through the linker at
   the call's lookup stage, selects `D`, queues the activation, checks the
   argument count against `D`'s parameters, registers `D.param[j] → current
   work` for every parameter (so bottom reads still wake the caller), and
   raises each non-bottom parameter fact on argument `j`.
3. After the work completes, activations are applied: `D` is discovered if
   new, and its output request is retained and merged into already declared
   return operands. Return rules visited later check the request's arity and
   raise its facts on their operands.

**Discovery** records the context first (so recursion never restarts it), then
enqueues every statement of its body and structured children, skipping nested
callable definitions' bodies. It executes no rules. Normal propagation runs
these initial visits, including return declarations and calls. Fact raises
join immediately; later changes schedule dependents through the table above.
Thus a call may observe demand from an earlier initial visit without depending
on block storage order.
The public backward `analyze` methods return the converged `AnalysisResults`
(see [Reading results](#reading-results--analysisresults)). The
root's `response` is the `Product<V>` of parameter facts in entry-parameter
order, dual to forward analysis's return product. The two-point fact type is
`Demand::{Dead, Live}`. Exact products are checked against discovered return
arity; all-bottom products still seed intrinsic roots.

Roots of an analysis are the supplied result lattice values, selected positionally,
plus the control roots.
A root's control roots are seeded even when every supplied fact is bottom, while a callee is discovered only when
a call result is demanded. Discovery is deferred to the end of the work that
activated the callee, so rule dispatch never re-enters itself and no nested
fixpoint runs.

Arity errors, resolution errors, and unsupported `UnGraph` callee bodies are
errors, never opaque fallbacks. There is no opaque-call policy. Indirect calls
and closures are unsupported: like their forward rules, the `Lambda`/`Bind`
demand rules return errors.
Each `analyze` is one fresh analysis: it consumes the engine, and the
`AnalysisResults` it returns cannot run again. Within that analysis shared
callees are discovered and solved once, and a request whose summary key matches
an earlier context of the same analysis joins into it. An error drops the
engine, so a failed discovery is never reused.

### Reading results — `AnalysisResults`

Every abstract engine's `analyze` consumes the engine and returns
`AnalysisResults<K, A, V, Sem>`: the owned result of exactly one converged analysis,
with context key `K`, anchor `A`, lattice value `V` and semantic key `Sem`. It
has no `analyze` of its own, so it always has one root and never mixes two
runs. Every engine produces the same type: constprop
`AnalysisResults<P::Key, SSAValue, V, ForwardEval>`, demand
`AnalysisResults<P::Key, SSAValue, V, StrongDemand>`, liveness
`AnalysisResults<LinkTarget, ProgramPoint, V, ClassicLiveness>`. It holds no engine
and no borrow of `Program<S>`. `Sem` is a zero-sized marker, so two keys
sharing a solver shape still produce distinct result types. Every read is an
ordinary method with one body, the same for every engine; there is no trait to
import and no engine-specific helper (read demand with `fact`):

```rust
impl<K, A, V, Sem> AnalysisResults<K, A, V, Sem> {
    // per context
    pub fn root(&self) -> &K;
    pub fn contexts(&self) -> impl Iterator<Item = &K>;
    pub fn callable_of(&self, &K) -> Option<LinkTarget>;
    pub fn fact(&self, &K, A) -> Option<&V>;
    pub fn facts(&self, &K) -> impl Iterator<Item = (A, &V)>;
    pub fn response(&self, &K) -> Option<Product<V>>;

    // per callable
    pub fn callables(&self) -> impl Iterator<Item = LinkTarget>;
    pub fn contexts_of(&self, LinkTarget) -> impl Iterator<Item = &K>;
    pub fn joined_fact(&self, LinkTarget, A) -> Option<V>;
    pub fn joined_facts(&self, LinkTarget) -> FactStore<A, V>;
    pub fn joined_response(&self, LinkTarget) -> Option<Product<V>>;

    // per stage
    pub fn joined_fact_at(&self, CompileStage, A) -> Option<V>;
}
```

`K` is the context key and `A` is the anchor (`SSAValue` or `ProgramPoint`).

A **context** is one analyzed copy of a callable under specific boundary
facts. Facts are read at three levels: per context, per callable (the join
over the callable's contexts), and per stage (the join over the stage's
contexts). The **root** is the context `analyze` was asked
for. It is a handle, read like any other context; it exists because the
root's callable can have other contexts (recursion).

| | Constprop | Demand | Liveness |
|---|---|---|---|
| `K` | `ConstPropSummaryKey` | `DemandSummaryKey` | `LinkTarget` |
| `contexts()` | selected contexts | discovered contexts | the root |
| `callable_of` | recorded target | recorded target | the context itself |
| `fact` / `facts` | the context's environment | the context's environment | the root's environment |
| `response` | joined return; `None` if no `ret` was reached | entry-parameter facts | `None` (calls are not followed) |

`callable_of` is identity (which callable); `facts` is data (what was
concluded). With `LinkTarget::body`, `callable_of` leads from a context to its
IR.

The **response** is what a context answers its caller. A callable's inputs
each have one SSA value, its parameter; its outputs do not, because output `i`
is fed by operand `i` of every return site. So constprop's return is context
metadata, not an anchored fact, and it cannot be derived from operand facts:
it joins only the *reached* return sites, and it distinguishes "never
returned" (`None`) from "returned nothing" (an empty product). Demand is the
mirror image: its response sits on the parameters, which are SSA values.

Per-callable answers are computed on request from the per-context
environments and are never stored. They join the contexts **reached from the
root**: they claim nothing about callers the analysis did not visit, and
whether that is safe for a rewrite is the client's decision.

`joined_fact_at(stage, anchor)` is the same join for a reader that knows an
anchor but not its callable, such as a rewrite rule at a statement. It joins
the anchor's fact over every context at `stage`. Anchors are allocated per
stage (`%5` at `source` and `%5` at `lowered` are different values, and a
cross-stage analysis holds both), and the entity an anchor names belongs to
one callable, whose contexts are the only ones with a fact for it. So the
answer equals `joined_fact` for that callable.

`AnalysisResults` owns five things, all built once when `analyze` finishes: the root,
the engine's fact store (moved, not copied), each reached context's callable
and response, and two indexes of the contexts' environments, by callable and
by stage. `contexts_of` reads the first and maps each environment back to its
context through `EnvStore::key`, so a per-callable query visits only that
callable's contexts; `joined_fact_at` reads the second, so a per-stage query
visits only that stage's contexts. Responses are stored per engine:
constprop's joined return, demand's entry-parameter facts (bottom where absent), and `None` for
liveness. Worklists, caller dependencies, frame stacks, linkers, and program
references are discarded. Every engine builds its result with the public
`AnalysisResults::new(root, env, contexts)`, so a downstream engine returns the
same type and its readers use the same methods.

Every per-context query is keyed by context, so a context is a query key and
`response`/`facts` its value. That keeps the API compatible with a later
query-based (memoized, incremental) engine, which this is not.

The program may be edited or dropped while results remain readable. These
are facts about the analyzed program, not automatically valid facts about
edited IR; clients are responsible for invalidation.

The named entry points `ConstProp`, `DemandAnalysis`, and `DenseLiveness`
all return `AnalysisResults`.

### Engine internals: stage dispatch and IR queries

Two mechanisms keep engines generic over stage enums:

- `InterpDispatch<I>` (derived) — monomorphic dispatch of statement
  interpretation to each stage's language, mirroring `ParseDispatch`. The
  engine sets its current location and dispatch forwards it to the matching
  `Interpretable<I, I::Semantics>` rule.
- `StageQuery` — a bound bundle over kirin-ir's `StageDispatch`/`StageAction`
  machinery for language-independent IR facts (block parameters, statement
  order, CFG entry, specialization validation, callable-body discovery, symbol
  resolution). Derived dialects, including those with no callables, supply
  `HasCallableBody` without requiring an interpreter or semantic rules for the
  query. Used by engines and linkers internally.

## Custom traversal and policies

Both engines are frame-stack drivers over one **shared protocol**. Compiler
authors can customize engine traversal without forking the mechanism. In the
concrete engine, the compiler author defines a private `FrameStackItem` enum, narrow
child conversions, and a public language-level wrapper
over `ConcreteInterpreterCore`. `SparseForwardEffect::Push` carries the private
stack-item type, but dialect code reaches it only through generic conversion bounds and
never names its type or variants. Sparse-forward abstract and dense backward now
follow the same member-to-composition dependency rule; sparse backward needs no
heterogeneous composition because its sole `DemandFrame` never pushes a
differently typed child. A distinct request vocabulary remains tabled until an
engine demonstrates that requesting and storing a child are meaningfully
different states. `StandardAbstractFrame` remains public pending the separate
abstract facade/core API review.

### Shared protocol vs. forward engine capabilities

`Frame`, `FrameEngine`, `FrameEffect`, and `drive_frames` are **shared and
direction-neutral** — they say nothing about a value domain or direction, and
the backward engines reuse them as-is. On top of that neutral protocol sit the
per-direction engine-capability surfaces: the forward **component traits**
below, composed by the `ForwardFrameEngine` / `ForwardDataflowFrameEngine`
umbrellas, and `DenseBackwardFrameEngine` for the dense backward engine
(statement dispatch, point-state access, edge absorption against the converged
summaries, per-point recording). The sparse backward engine needs no capability
surface at all — its `DemandFrame` runs only on the concrete driver, on which
its rules dispatch.

**"Engine" means three different things**, so the names are kept distinct:

| name | what it is |
|---|---|
| `drive_frames` | the **frame-stack driver** — the loop. The only thing called a driver at this layer; `ForwardDriver`/`DenseBackwardDriver` are fixpoint-driver *structs*, not capability traits. |
| `FrameEngine` | the **minimal engine contract** the generic frame stack needs: a total `Error` type, nothing more. |
| `ForwardFrameEngine` | the **full engine capability set** used by the standard concrete composition. |
| `ForwardDataflowFrameEngine` | the capability set used by the standard forward-abstract composition. |
| component traits | narrowly scoped **services used by individual frames**. |

#### The forward capability model

Forward capabilities are split by **what one frame needs**, not by what one
engine happens to provide. A frame's bound is then a precise statement of which
engine operations it can reach, and an engine that implements only part of the
surface still runs the frames it can support.

| trait | capability | required by |
|---|---|---|
| `StatementDispatch: Interp` | `run_statement` — dispatch to the dialect rule | every executing frame |
| `Env: Interp` | `env_read`/`env_write` at `Env::Anchor` (`core/env/services.rs`) | every frame that touches storage |
| `SSABinding: Env<Anchor = SSAValue>` | `bind_values` (blanket-implemented, `core/env/services.rs`) | `CallFrame`, the block/graph walkers |
| `BlockQueries: Interp` | `block_params`/`first_statement`/`next_statement` | `BlockCursor`, `BlockFrame`, `AbstractBlockFrame`, dialect block walkers |
| `CFGQueries: BlockQueries` | `cfg_entry` | `CFGFrame` |
| `DiGraphQueries: Interp` | `digraph_walk_plan` (default: `NoDefaultWalker`) | `DiGraphFrame`, `AbstractDiGraphFrame` |
| `CallServices: Interp` | `alloc_env`/`free_env`/`resolve_callee`/`discover_body` | `CallFrame`, *together with* `Env<Anchor = SSAValue>` |

**The `*Queries` traits are read-only, and only require `Interp`** — so nothing
on them can touch SSA storage, and their names cannot hide a store mutation. The
one operation that needs both a query and a write, binding a block's parameters
to incoming actuals, lives on the crate-private `BlockBinding` extension
(bounded `SSABinding + BlockQueries`) instead. A frame that binds a block entry
therefore spells that requirement out: `BlockCursor::bind_entry` and
`::enter_block` take `Env<Anchor = SSAValue> + BlockQueries`, while `::advance`
takes `BlockQueries` alone and `::write_child_results` takes
`Env<Anchor = SSAValue>` alone.

`Env` is *using* an environment: one read and one write, at whichever
`Env::Anchor` family the engine attaches facts to. Positional binding into SSA
slots is only meaningful for an SSA-anchored engine, so it lives on the
blanket-implemented `SSABinding` rather than narrowing `Env` for everyone — the
same read/write vocabulary then serves a dense, `ProgramPoint`-anchored engine
unchanged (`PointAnchoredEngine` in `tests/frame_engine_capabilities.rs` is that
assertion). Binding still goes through `env_write`, so an engine's merge and
absence policy apply to bound values too. `Env` deliberately stops there. Choosing
a *context key* is analysis policy, so `EnvStore::get_or_allocate` stays internal to
the engine that has a policy; and *creating or retiring* an activation is the
call boundary's business, so `alloc_env`/`free_env` are on `CallServices`.

**The two are independent siblings on `Interp`** — neither is a supertrait of
the other — because they answer different questions: "what does an access to
this activation mean?" versus "where do activations come from, and whose body am
I entering?". A frame consuming both names both:

```rust
impl<I, F, V, E, T> Frame<I, F> for CallFrame<V, T>
where I: CallServices<Value = V, Error = E> + Env<Anchor = SSAValue>, ..
```

That keeps the bounds honest in both directions. A frame that only reads and
writes an activation — `ScfForFrame`, `BlockCursor::write_child_results` — names
`Env` and claims no lifecycle it never exercises. An engine that can
create and retire activations owes no value-access policy for doing so. And the
forward abstract engine gets storage access without a call convention it never
performs — `AbstractOnlyEngine` in `tests/frame_engine_capabilities.rs`
implements `Env` with no `CallServices` at all.

Within `CallServices` the lifetime pair is deliberately **not** split further:
the standard `CallFrame` consumes `alloc_env`/`free_env` together, and their
pairing is a safety property (an `alloc_env` without its `free_env` leaks; a
second `free_env` double-frees), so no engine should be able to offer half a
lifecycle. `CallServices::resolve_callee` applies the engine's configured
linker; `CallServices::discover_body` performs discovery on the returned target.
Neither carries a value product. They are two methods rather than one returning
a pair because a target determines its own body, so pairing them would admit a
body that contradicts the specialization record. Engine roots hold a program
and call `Linker::resolve` plus `LinkTarget::body` directly; `CallFrame` needs
the trait because it reaches the IR only through the engine. Compiler authors
configure resolution policy through `.with_linker(...)`. None of this makes the trait a convention: **`CallFrame`
still owns the calling convention** — the operation order, which completions are
legal, and freeing the activation exactly once.

`StatementDispatch` and `InterpDispatch` face opposite directions and are easy
to confuse. `InterpDispatch<I>` is implemented by a **stage/language** to route a
statement to the right dialect rule. `StatementDispatch` is implemented by the
**engine** and is what a *frame* calls: it stashes the current location
(`stage`/`statement`/`index`) so the rule can read it back through `Interp`, then
delegates to `InterpDispatch`.

Two umbrellas compose them, one per engine family. A stack-item composition's
engine must support the union of all admitted member continuations, while each
member itself should name only the component capabilities it consumes:

```rust
// Full concrete surface. Adds no methods; blanket-implemented. `Env`
// is listed explicitly: `CallServices` does not imply it.
pub trait ForwardFrameEngine:
    StatementDispatch + Env<Anchor = SSAValue> + CFGQueries + DiGraphQueries + CallServices {}
impl<T> ForwardFrameEngine for T
where T: StatementDispatch + Env<Anchor = SSAValue> + CFGQueries + DiGraphQueries + CallServices {}

// Abstract dataflow: the traversal it *shares*, plus merge/summarization.
// Notably NOT CallServices, and NOT CFGQueries.
pub trait ForwardDataflowFrameEngine:
    Env<Anchor = SSAValue> + StatementDispatch + BlockQueries + DiGraphQueries
{
    fn analysis_merge(..); fn contribute_return(..);
    fn summarize_call(..); fn max_iterations(..);
}
```

An abstract engine therefore **no longer inherits the concrete call lifecycle**.
That follows the semantics: forward abstract interpretation *summarizes* a call
(`summarize_call` → `AbstractCallFrame`) rather than descending into it, and
reaches a callable body's entry unit through the fixpoint driver's
`contribute_call_entry` rather than `cfg_entry`. Requiring its frame universe to expose
`alloc_env`, `free_env`, `resolve_callee`/`discover_body`, and `cfg_entry` was
demanding a call convention it never performs.
`tests/frame_engine_capabilities.rs` pins this down with deliberately
incomplete mock engines whose ability to compile *is* the regression test.

Binding values into an **explicitly selected** activation is
`SSABinding::bind_values(index, slots, values)`, not a method on any umbrella, so it is
no longer confusable with `SparseForwardInterp::write_results` (the
dialect-facing helper, which binds into the engine's *current* activation,
`interp.index()`). The two differ by *which activation*, not by what they do —
so neither name mentions the `Product` container it happens to accept.

```rust
pub enum FrameEffect<P, C, F = P> {
    Continue(P),
    Push { parent: P, child: F },
    Done,
    Complete(C),
}

pub trait FrameEngine { type Error; }          // direction-neutral anchor (no value domain)
impl<T: Interp> FrameEngine for T { type Error = <T as Interp>::Error; }

// One interface. A reusable member always resumes as Self while remaining
// generic over the configured child representation F.
pub trait Frame<I: FrameEngine, F = Self>: Sized {
    type Completion;
    fn step_into(self, &mut I)        -> Result<FrameEffect<Self, Self::Completion, F>, I::Error>;
    fn resume_done_into(self, &mut I) -> Result<FrameEffect<Self, Self::Completion, F>, I::Error>;
    fn resume_into(self, Self::Completion, &mut I) -> Result<FrameEffect<Self, Self::Completion, F>, I::Error>;
}

// The shared driver sees only the closed frame-stack-item enum.
pub fn drive_frames<I: FrameEngine, F: Frame<I, F>>(engine: &mut I, frames: &mut Vec<F>)
    -> Result<F::Completion, I::Error>;

// Forward-specific capability surface: one component trait per kind of
// traversal, plus two umbrellas — see "The forward capability model" above.
pub trait StatementDispatch: Interp  { /* run_statement */ }
pub trait BlockQueries: Interp       { /* read-only block queries */ }
pub trait CFGQueries: BlockQueries   { /* cfg_entry */ }
pub trait DiGraphQueries: Interp     { /* digraph_walk_plan */ }
pub trait Env: Interp                { /* type Anchor; env read/write */ }
pub trait SSABinding: Env<Anchor = SSAValue> { /* bind_values (blanket) */ }
pub trait CallServices: Interp       { /* alloc/free env, resolve_callee, discover_body */ }
pub(crate) trait BlockBinding: SSABinding + BlockQueries { /* bind_block_args */ }
```

**Members and stack items.** Concrete composition separates two roles that the old
total-frame design coupled in the wrong direction:

- a **member continuation** — `BlockFrame`, `CallFrame`, or a dialect-owned SCF
  frame. On `Continue`/`Push.parent`, it returns `Self`; it never constructs an
  enclosing enum variant;
- a **frame stack item** — a value of the private closed enum stored in `Vec<F>`. The enum exhaustively
  dispatches to members and maps `FrameEffect<Self, C, FrameStackItem>` into
  `FrameEffect<FrameStackItem, C, FrameStackItem>` at one composition root. Members remain
  generic over this child type and require only narrow conversions such as
  `F: From<BlockFrame<..>>`; they never name the stack-item enum or its variants.

The stack must be homogeneous in *type* while heterogeneous in *kind*, which is
why `F` is a closed sum type rather than `Box<dyn Frame>`: a run holds a
`CallFrame`, a `CFGFrame`, a `BlockFrame` and a dialect frame simultaneously.
The enum itself is meaningful closed-world configuration rather than accidental
boilerplate. Its repeated `From` and three-method dispatch arms are mechanical
boilerplate, but remain handwritten during this prototype so the contract can
stabilize before considering narrowly scoped code generation.

`Frame` is anchored only on `FrameEngine` (a total `Error`), **not** on the
forward value engine `Interp` — so the frame protocol is decoupled from forward
value interpretation and reusable by other analyses. Every `Interp` is a
`FrameEngine` by blanket impl. The engine owns a `Vec<F>` and calls
`drive_frames`, which pops the top frame, `step_into`s it, and applies the
returned `FrameEffect`. The forward component traits above are the richer
capability surfaces the *forward* frames call; each forward frame bounds only the
components it uses, and the concrete engine implements all of them (so it also
gets `ForwardFrameEngine` by blanket impl). `Frame<I, F>` encodes the settled
invariant that a member's next/parent state is always `Self`; only the child
representation varies. Concrete, sparse-forward abstract, and dense-backward
members all use this form. The outer stack-item composition maps member parents
with `map_next` and uses itself for `F`. Here `F` means only the configured
representation of a pushed child, never the member's own next/parent state.

Narrowest first, the shipped member frames now require:

| frame | bound |
|---|---|
| `ScfIfFrame` | `FrameEngine<Error = E>` — decides its arm before being built, so it touches no engine capability at all |
| `ScfForFrame` | `Env<Value = V, Error = E, Anchor = SSAValue>` — reads the loop bound/step, pushes a `BlockFrame` |
| `CallFrame` | `CallServices + Env<Anchor = SSAValue>` — creates/frees the callee activation and binds results into the caller's; no dispatch, no statement-effect algebra |
| `BlockCursor` | per operation: `BlockQueries` (query) / `Env<Anchor = SSAValue> + BlockQueries` (bind entry) / `Env<Anchor = SSAValue>` (bind child results) |
| `DiGraphFrame::finish`, `AbstractDiGraphFrame::finish` | `Env<Anchor = SSAValue>` — the schedule is already consumed; only the yields are read |
| `BlockFrame` | `BlockQueries + StatementDispatch + SparseForwardInterp` |
| `CFGFrame` | `CFGQueries + StatementDispatch + SparseForwardInterp` |
| `DiGraphFrame` | `DiGraphQueries + StatementDispatch + SparseForwardInterp` |
| `AbstractBlockFrame`, `AbstractCallFrame`, `AbstractDiGraphFrame` | `ForwardDataflowFrameEngine` (+ `SparseForwardInterp` for the walkers) |
| private concrete `FrameStackItem` enums | union of their member bounds; exhaustive dispatch is local to the composition root |
| `StandardAbstractFrame`, other abstract stack-item enums | union of their member bounds; exhaustive dispatch is local to the composition root |

### Concrete frames — members and the private stack-item enum

`ConcreteInterpreter` uses a private default composition containing
`BlockFrame`, `CFGFrame`, `DiGraphFrame`, and `CallFrame`. A language that adds
structured continuations defines its own private `FrameStackItem` enum and a
small public wrapper over `ConcreteInterpreterCore<.., FrameStackItem>`.

This is an explicit composition root, not a public interpreter abstraction. For
example, toy-lang's `ToyFrame` stores the four framework computations plus
`ScfIfFrame`/`ScfForFrame`; only its `From<Child>` impls and exhaustive `Frame`
dispatch name stack-item variants. None of the six member frames knows the enum
exists. `#[derive(Frame)]` generates the three dispatch methods and ordinary
`From<Member>` injections for single-field enum variants. All members share the
first variant's completion type. Toy-lang keeps `From<CallRequest>` manual to
construct the configured `CallFrame`.
The derive preserves the composition's ownership; it introduces no `FrameBuild`
trait or member-side self-injection.
The derive defaults to `::kirin_interpreter`; use
`#[interpret(crate = path::to::interpreter)]` to select a renamed dependency or
re-export, matching the `Interpretable` derive's crate-path option.

A custom `CallBodyTraversal` can still replace callable-body traversal without
changing call lifecycle. Its methods return the generic child type, which the
current concrete configurations instantiate as their private stack-item type. The
workspace `tests/body_kinds.rs` test demonstrates that seam.

### Callable-body traversal — `CallBodyTraversal` / `DefaultCallBodyTraversal`

`CallFrame` bundles two separable concerns, and only the second is
configurable:

| Concern | Where | Configurable? |
|---|---|---|
| **call convention** — resolve the callee and body through the common callable-root protocol, allocate its activation, bind concrete boundary arguments, suspend, validate the completion kind, free the activation *exactly once*, bind results | `CallFrame` itself | **no** — this is where double-frees would live |
| **walker choice** — which child enters the callee body | `CallBodyTraversal<V, E, F>` | **yes** |

`Body` stays a closed vocabulary, so `CallFrame::step_into` still matches it
exhaustively; only the frame each arm builds is chosen by the traversal. The
default reproduces today's behaviour exactly:

| body | `DefaultCallBodyTraversal` | a custom `MyCallBodyTraversal` might use |
|---|---|---|
| `CFG` | `CFGFrame` | `MyCustomCFGFrame` |
| `Block` | `BlockFrame` | `BlockFrame` (delegate to the default) |
| `DiGraph` | `DiGraphFrame` | `MyScheduledGraphFrame` |
| `UnGraph` | `NoDefaultWalker` | `MyCircuitWalker` |

The traversal is selected by the **compiler/language author** as the `T` parameter
of the `CallFrame<V, T>` variant in the private stack-item enum. `CallFrame<V>` continues
to mean `CallFrame<V, DefaultCallBodyTraversal>`. The stack-item enum's focused
`From<CallRequest<V>>` conversion constructs that configured `CallFrame<V, T>`.
A dialect crate
may *offer* reusable walkers or traversals, but a callable dialect should not
permanently fix one traversal for every engine.

**Concrete execution only, and deliberately so.** Concrete execution descends
into a callee — `CallFrame` → body walker → completion → `CallFrame`. Forward
abstract interpretation does not: `AbstractCallFrame` *summarizes* the call while
the fixpoint engine separately maps a callable body to a `(EnvIndex,
Body::Block)` or `(EnvIndex, Body::DiGraph)` work item in
`contribute_call_entry`. Customizing that would be an abstract body-entry
policy, not this one. The backward engines differ further —
sparse backward uses SSA values as owners and never walks callable bodies through
a call frame; dense backward uses block owners and reverse walks. If those ever
need configurable representation traversal, add engine-family-specific policies;
do not make IR owners supply walkers.

**Not consulted for nested bodies.** `scf.if`/`scf.for` enter their Blocks
through their own dialect frames (chosen per engine by `ScfIfDispatch` /
`ScfForDispatch`), which then reuse a framework `BlockFrame`. Those are *nested*
bodies — they borrow the caller's activation and exit by `Yield` — so the
call-body traversal plays no part.

### Abstract frames — member continuations and abstract composition roots

`SparseForwardInterpreter` is generic over an abstract stack-item type `F`
(default `StandardAbstractFrame`). The standard abstract member frames
(`AbstractBlockFrame`, `AbstractCallFrame`, `AbstractDiGraphFrame`) implement the
same `Frame` protocol, but their traversal is the abstract one: a CFG block worklist
that joins/widens at merge points, `Branch` exploration, single-block
body walks that complete on `Yield`, dependency-ordered graph passes, and
per-key call summarization. A custom enum composes them with ordinary
`From<Member>` conversions and exhaustive `Frame` dispatch. `ToyAbstractFrame`
adds the dialect-owned `AbstractScfIfFrame` and `AbstractScfForFrame`; no member
constructs a `ToyAbstractFrame` variant.

**Work items and the body vocabulary.** The forward fixpoint's work items are
`(EnvIndex, Body)`: `Body::Block` (one CFG block walk) and `Body::DiGraph` (one
whole graph body). A context's entry arguments are its entry unit's parameter
facts, and its return is one `Option<Product<V>>` on the context, next to the
walks that call it. `contribute_call_entry` is the single place a callable body
becomes executable work, translating the closed `Body` vocabulary into a unit:
`CFG` → its entry block, `Block` → itself, `DiGraph` → itself. Entries (call and
edge arguments) merge into a unit's parameters through the analysis policy —
join, then widen by visits — and schedule the unit on first reach or when a
parameter rose. A rising SSA fact reruns, through the IR's use list, the
innermost reached unit around each use outside its defining unit. A graph is one
unit because a single dependency-ordered pass is
*exact* for a DAG — no intra-graph widening is needed, and convergence pressure
comes only from entry widening when a new call site raises the graph's ports. On
completion a graph has no successor edges; its declared yields become the
function's return contribution. `UnGraph` bodies are rejected with
`NoDefaultWalker`: an undirected graph has no derivable traversal order, and
unlike the concrete engine's `CallBodyTraversal` there is currently no seam
through which a compiler could supply one. Analogously,
The generic engine requires `From<AbstractDiGraphFrame>` at the composition
boundary, so omitting the graph owner walker is now a compile-time composition
error rather than a fallible build-trait default.

`AbstractDiGraphFrame` differs from the concrete `DiGraphFrame` in exactly one
substantive way: a `Call` effect pushes an `AbstractCallFrame`, routing the call
through `summarize_call` instead of descending into the callee. Descending would
neither widen nor terminate on recursion.

Abstract frames need a few capabilities beyond the traversal they share with
concrete execution, on `ForwardDataflowFrameEngine: Env +
StatementDispatch + BlockQueries + DiGraphQueries` —
`analysis_merge`, `contribute_return`, and `summarize_call`. It does **not**
extend `CallServices`: `AbstractCallFrame`'s single engine requirement is
`summarize_call`, so summarizing a call needs no call convention at all. Nor
`CFGQueries`, since the entry unit of a callable body arrives via the
driver's `contribute_call_entry` rather than `cfg_entry`. The interprocedural
protocol stays **atomic in the engine**:
`summarize_call` performs resolve → key → join-into-callee-entry → record-caller
(*including same-key recursion*) → read-return-summary in one step, so a custom
frame chooses *what to traverse* but cannot reorder the summary protocol and
break soundness.

### Shared fact storage and environments

`FactStore<A, V>` is the common anchor-to-payload map for interpreter values and
analysis facts. Anchors need only `Eq + Hash`; payloads need no lattice contract
for ordinary lookup and assignment. `set` assigns and `get` returns `None` for an
absent anchor.

`EnvStore<K, A, V>` is the environment **storage container**, and it owns both halves
of environment identity:

```rust
context_indices: HashMap<K, EnvIndex>,          // which context an environment belongs to
environments:    Arena<EnvIndex, Option<Environment<K, A, V>>>,  // its facts (one FactStore each)
```

Fact maps stay separate per environment, so equal anchors under different
contexts never collide. `alloc()` returns a fresh unkeyed environment;
`get_or_allocate(K)` returns the live environment for a context or allocates and
registers one; `read`/`write`/`free`/`environment` are the remaining operations.
Each environment remembers the key it was registered under, so `free` drops the
context association in constant time — a later `get_or_allocate` of the same key
therefore allocates a fresh environment rather than resurrecting a dead one.
Freed indices are never reused.

The container is deliberately ignorant of what it stores. It knows nothing about
constprop, bottom values, widening, dependencies, or scheduling; `write` assigns
and never joins; and `read` reports an absent anchor as `Ok(None)` rather than
interpreting it, so an invalid `EnvIndex` (an error) stays distinguishable from
an anchor that holds nothing. Backward analyses still use `FactStore` directly
with their existing scoped anchors instead of allocating environments; migrating
them onto `EnvStore<LinkTarget, _, _>` is the remaining work.

**Who decides what.** The layering is:

| layer | decides |
|---|---|
| sparse-forward analysis | summary identity — the key `K` from a resolved target and abstract arguments |
| `EnvStore<K, A, V>` | mapping that identity to a live environment, and holding its facts |
| `Env` | what an access *means* for this engine (unbound-is-an-error vs. bottom, assign vs. join), at its `Env::Anchor` family |
| `CallServices` | activation lifetime (`alloc_env`/`free_env`) plus callable resolution (`resolve_callee`/`discover_body`) — a sibling of `Env`, not a subtrait |
| `CallFrame` | *when* those lifetime operations run, and pairing them exactly once |
| fixpoint driver | dependencies, worklist |

Keyed allocation never reaches a shared engine surface: `CallServices` exposes
only the unkeyed `alloc_env`/`free_env`, and the sparse-forward engine calls
`get_or_allocate` internally with the key selected by the analysis.
Concrete execution has no context identity at all — its container is
`EnvStore<Infallible, SSAValue, V>`, whose uninhabited key type makes it *impossible*
for two calls to share an environment through a common key.

### Sparse-forward analysis definitions

`SparseForwardAnalysis<V>` defines a bounded `SummaryKey` for one analysis.
The separate `WideningStrategy<V>` contract defines entry merging. The solver
resolves calls before asking for a key. It merges the original arguments into
the selected entry and records the dependency on its return summary. A reached
call contributes its current argument facts, including bottom. A newly reached
callee entry is scheduled even when all its argument facts are bottom.

Constprop keys by the resolved target and the full abstract argument tuple.
That includes unknown values and partial aggregates. Through the same
`SummaryBudget` as demand, it admits up to 64 distinct tuples per target by
default and merges later, unadmitted tuples into one overflow summary. To
override the limit, pass `ConstPropAnalysis::with_budget(limit)` to
`ConstProp::new_with_analysis`. Existing keys stay stable for the duration of
the analysis.
This keeps recursive constant calls precise while there is budget to admit
their tuples. Factorial and Fibonacci are runnable examples in
`example/toy-lang/programs/`.

## Design rules

1. **Dialects are engine-blind.** Undecidedness is expressed by the value
   domain (`is_truthy`/`loop_condition` returning `None`); for cf it surfaces as
   `SparseForwardEffect::Branch`, for control dialects it is handed to the dialect's own
   frame. One `Interpretable` impl serves every engine; a control dialect's
   *frames* may have separate concrete/abstract forms, built per-engine through a
   dialect dispatch trait.
2. **Linkers are components.** A compiler author can supply a linker by
   value. Each sparse-forward analysis defines its own summary identity. Its
   entry merging uses `WideningStrategy`.
3. **Fixpoints live in engines.** Dialects contribute one-step transfer
   relations; joins, widening, summaries, and convergence are engine code.
4. **Derives are named after traits.** A new derive name is a new concept;
   only introduce one alongside a trait of the same name.

## Status and deferred work

- The engines share the direction-neutral `FrameEngine`/`Frame`/`FrameEffect`/
  `drive_frames` protocol. Concrete execution hides its private default
  stack-item enum behind `ConcreteInterpreter`; language-specific private roots
  reuse `ConcreteInterpreterCore<.., F>`. Sparse-forward abstract and dense
  backward now follow the same dependency rule: member continuations resume as
  `Self`, and composition roots alone own conversions and exhaustive dispatch.
  The parallel `FrameBuild` and SCF `Build*` injection families are gone, and
  `Frame<I, F>` retains only the child-representation generic needed by
  heterogeneous stacks. Sparse backward is the control case: its sole
  `DemandFrame` never pushes a differently typed child, so it has no total-enum
  composition problem. The request-versus-stack-item and public facade/core
  API questions remain deferred. `Frame` stays anchored on `FrameEngine` (a
  total error), not on `Interp`, so the protocol is reusable beyond forward
  value interpretation.
- The per-statement effect is the associated type `I::Effect`, **per analysis**
  — forward execution/abstract interpretation use the `ForwardEval` semantics
  whose `Effect` is `SparseForwardEffect`. The backward analyses are
  **implemented** on this seam, as two distinct kinds (deliberate deviations
  from the earlier sketch noted inline):
  - **Strong liveness / demand** (`StrongDemand`,
    `SparseBackwardInterpreter`): `Interp::Value` is the *per-SSA-value* demand
    fact (`kirin_demand::Demand`), not a `LiveSet` — the sparse fact anchors to
    values, mirroring the forward per-value model. Helpers are
    `is_demanded`/`demand` (on `DemandInterp`) plus the purity-aware `demand_uses_if_observable`
    (rather than the sketched `live_after`/`use_def` names); the effect is
    `SparseBackwardEffect::Next` or `Call`. Facts are keyed
    `(EnvIndex, SSAValue)`, and a rise reruns the statements that translate it
    (work items `(EnvIndex, Statement)`); scf converges loop-carried
    demand with **no frames**, and demand crosses calls on the same worklist
    (see [Interprocedural demand](#interprocedural-demand)).
  - **Classic per-point liveness** (`ClassicLiveness`,
    `DenseBackwardInterpreter`): here `Interp::Value` *is* the point state
    (`LiveSet`), realizing the sketch's `Value = LiveSet` — with the textbook
    kill/gen transfer (`gen_uses_kill_defs`, purity-irrelevant). Each
    `analyze` solves one callable from fresh state in one `EnvStore`
    environment; work items are `(EnvIndex, Body::Block(block))`, and every
    recorded program point (block boundaries, `Before`/`After` statement
    points, nested structured-block boundaries) joins into that environment,
    so a block's `BlockEntry` always equals its first statement's `Before`.
    A rise of a block's `BlockEntry` reruns the predecessors that read it.
    Results are read through `AnalysisResults` with the analyzed
    `LinkTarget` as the only context; scf owns dense frames (arm-join, loop fixpoint). Classic liveness consumes finalized IR
    directly and does not require a sparse-demand pre-pass.
  The two analyses live in separate crates (`kirin-demand`, `kirin-liveness`)
  that do not depend on each other. Filtering a dense set by demand drops
  values no root needs, but only over-approximates per-point strong liveness:
  a value can be live at a point through a faint use while its demand comes
  from another use. Because the `Semantics` parameter distinguishes impls, one dialect
  carries all three rules at once, as every shipped dialect demonstrates.
- Constprop uses bounded abstract argument tuples for call summaries. Summary
  identity belongs to the analysis and the solver manages the fixpoint.
- First-class function values (`Lambda`/`Bind` as values, `Callee` from an
  SSA value) are not yet supported by either engine.
- Custom-linker targets are checked during body discovery: an absent record
  returns `MissingSpecializationRecord`, and an absent definition statement
  returns `MissingStatement`.
