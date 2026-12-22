# AGENTS.md

## Principles

- less standalone function is better
- every module only expects a few names to be imported, do not create giant sets of new names
- if we have a lot of implementations (over 200 lines), it is better to split them into multiple files.
- use `mod.rs` over `<name>.rs` for modules that contain multiple files.
- `mod.rs` should stay lean: only module declarations (`mod`), re-exports (`pub use`), and prelude definitions. Move substantial logic into sibling files within the same directory.
- when creating tests, always put common tools created for testing in the `kirin-test-utils` crate, unless they are specific to a single crate.
- **No unsafe code.** All implementations MUST use safe Rust. Do not use `unsafe` blocks, `mem::zeroed()`, `mem::transmute()`, `MaybeUninit`, raw pointers, or any other unsafe constructs. If a problem seems to require unsafe, redesign the approach to use safe alternatives (e.g., `Option` for tombstones, `enum` for tagged unions, bounds/trait constraints for type safety). Existing unsafe code is a bug to be fixed, not a pattern to follow.

## Build and Test

### Pre-commit setup

Before committing, ensure the prek hook is installed. A checked-in `prek.toml`
does not install Git hooks automatically. Run this setup for a fresh clone;
linked worktrees normally share the repository's hooks directory.

```bash
mise install
rustup toolchain install 1.98.0 --profile minimal --component rustfmt --component clippy --component rust-src
mise exec -- prek install
mise exec -- prek validate-config prek.toml
```

`mise install` also installs sccache, and mise sets `RUSTC_WRAPPER=sccache`
wherever it is active (activated shells, `mise exec`, the prek hooks), so
checkouts and worktrees on one machine share compiled dependencies. CI uses the
official `mozilla-actions/sccache-action` with the GitHub Actions cache, pinned
to the same sccache version (keep the two in step). sccache does
not cache incremental compiles, so in the dev profile it mostly saves rebuilding
dependencies; `CARGO_INCREMENTAL=0` builds are cached in full. Do not set
`CARGO_INCREMENTAL=1` explicitly (sccache rejects it). To opt out locally, put
`[env] RUSTC_WRAPPER = ""` in an untracked `mise.local.toml`.

The hooks run formatting, workspace checks, and Clippy with warnings denied.
Rust hooks use CI's pinned toolchain; keep their version and commands aligned
with `.github/workflows/rust-ci.yml` when updating CI. They also run for Cargo
manifest, lockfile, and hook-configuration changes where applicable.
Run `mise exec -- prek run --all-files` to check the repository manually.
Do not bypass failing hooks; fix the failure before committing. Passing tests
alone does not replace the hook checks.

```bash
cargo build --workspace          # Build all crates
cargo nextest run --workspace    # Run all tests (preferred, parallelizes test binaries)
cargo nextest run -p kirin-chumsky  # Test a single crate
cargo nextest run -p kirin-derive-chumsky -E 'test(test_parse_add)'  # Run a single test
cargo test --doc --workspace     # Run doctests (nextest does not support doctests)
cargo fmt --all                  # Format code
cargo insta review               # Review snapshot test changes
cargo build -p toy-lang          # Build the toy language example binary
cargo run -p toy-lang -- parse example/toy-lang/programs/add.kirin  # Parse an example program from repo root
cargo run -p toy-lang -- run example/toy-lang/programs/add.kirin --stage source --function main 3 5  # Execute toy-lang main with i64 args
cargo run -p toy-lang -- run example/toy-lang/programs/branching.kirin --stage source --function abs --constprop 7  # Run constprop fixpoint analysis on toy-lang
cargo nextest run -p toy-lang    # Run toy language example tests
cargo build -p toy-qc            # Build the toy quantum-circuit example binary
cargo run -p toy-qc -- parse example/toy-qc/programs/bell_pair.kirin  # Parse a toy-qc example program from repo root
cargo nextest run -p toy-qc      # Run toy-qc example tests
cargo build -p kirin-interpreter  # Build the frame-fusion interpreter crate
cargo nextest run -p kirin-interpreter  # Run interpreter crate tests
cargo build -p kirin-derive-interpreter  # Build interpreter derive proc-macro crate
cargo nextest run -p kirin-derive-interpreter  # Run derive crate snapshot/unit tests
cargo nextest run -p toy-lang -E 'test(interpreter)'  # Run toy-lang interpreter tests
```

Rust edition 2024. No `rust-toolchain.toml`; uses the default toolchain.

## Commit Messages

Use [Conventional Commits](https://www.conventionalcommits.org/): `<type>(<scope>): <description>`

Examples: `feat(chumsky): add cfg parser`, `fix(derive): handle empty enum variants`

Avoid large paragraphs in commit messages, keep them concise and focused on the changes made.

## Project structure

- `example` contains example code of the top-level crate `kirin`
- `tests` contains integration tests for the top-level crate `kirin`
- `crates` contains the crates that make up the project, most implementation can be found here.
- `docs/design` contains core design documents: syntax design, IR data structure design, text format specs, and semantic rule definitions. These are checked into git.
- `docs/plans` contains implementation plans. Checked into git.

### Subsystem Groupings

Named subsystem groupings for scoping implementation, review, and maintenance work:

| Subsystem | Crates |
|-----------|--------|
| `ir` | kirin-ir |
| `parser` | kirin-chumsky, kirin-derive-chumsky |
| `printer` | kirin-prettyless, kirin-derive-prettyless |
| `interpreter` | kirin-interpreter, kirin-derive-interpreter |
| `derive` | kirin-derive-toolkit, kirin-derive-ir, kirin-derive-chumsky, kirin-derive-interpreter, kirin-derive-prettyless |
| `dialects` | kirin-cf, kirin-scf, kirin-constant, kirin-arith, kirin-bitwise, kirin-cmp, kirin-function |
| `rewrite` | kirin-rewrite, kirin-wildcard, kirin-derive-wildcard, kirin-database |

### Dialect Domain Context

Each dialect crate targets a specific domain. Use this context when reviewing or changing dialect behavior:

| Crate(s) | Domain | Key References |
|-----------|--------|----------------|
| kirin-cf, kirin-scf | Compiler Engineering | Control flow graphs, SSA form, structured control flow (Cytron et al.), dominance, loop nesting |
| kirin-arith, kirin-bitwise, kirin-cmp | Numerics / Arithmetic | Type promotion rules, overflow semantics, IEEE 754, comparison semantics |
| kirin-function | PL / Lambda Calculus | Function application, closures, specialization, parametric polymorphism, calling conventions |
| kirin-constant | Compile-time Evaluation | Constant folding, staged computation, compile-time value semantics |
| kirin-ir (core) | Compiler IR Design | MLIR (Lattner et al. 2020), SSA form, regions/blocks/operations, arena-based IR |
| kirin-interpreter | Abstract Interpretation | Cousot & Cousot framework, lattice-based analysis, widening/narrowing, fixpoint computation; frame-fusion driver |

For user-defined dialects not in this table, ask the user for domain context during review planning.

### Crates

**Core:**
- `kirin-ir` — IR types, `Dialect` trait
- `kirin-lexer` — Logos tokenizer

**Parser/Printer:**
- `kirin-chumsky` — Parser traits (`HasParser`, `HasDialectParser`, `EmitIR`), text APIs (`ParseStatementText`, `ParseProgramText`)
- `kirin-prettyless` — Pretty printer (`PrettyPrint`)
- `kirin-derive-chumsky` — `#[derive(HasParser, PrettyPrint)]` (proc-macro + code generation)

**Interpreter:**
- `kirin-interpreter` — interpreter framework. Shared pieces: `Interp`, `Interpretable<I, Semantics>`, `Frame`/`drive_frames`, and the worklist fixpoint driver (`StandardFixpointInterpreter`). **Semantics vs shape**: dialect rules dispatch on a `SemanticKey` (`ForwardEval`, `StrongDemand`, `ClassicLiveness`, or a downstream key — the Rust analogue of Kirin 1.0's string keys like `"main"`/`"typeinfer"`/`"constprop"`/`"qubit.address"`); each key declares the `AnalysisShape` its solver runs on (`SparseForwardShape`/`SparseBackwardShape`/`DenseForwardShape`/`DenseBackwardShape` — mechanics only, never dispatch tags). Two keys may share one shape. Each key joins its shape's *family* (`SparseForwardSemantic`/`SparseBackwardSemantic`/`DenseForwardSemantic`/`DenseBackwardSemantic`), and the engines/transfers are generic over the key with the canonical default (`SparseForwardTransfer<..., Sem = ForwardEval>`, `SparseBackwardInterpreter<..., Sem = StrongDemand>`, `DenseBackwardInterpreter<..., Sem = ClassicLiveness>`), so a downstream key reuses an engine by instantiating `Sem`. Engine traits are shape-generic mechanics (`SparseForwardInterp` read/write; `SparseBackwardInterp` fact/`raise_fact`/effect/topology; `DenseBackwardInterp` insert/remove point facts); semantics-specific helper vocabulary lives in key-pinned helper traits (`DemandInterp`: `demand`/`is_demanded`/`demand_uses_if_observable`; `ClassicLivenessInterp`: `gen_live`/`kill_def`/`gen_uses_kill_defs`) — demand rules bind `DemandInterp`, classic-liveness rules bind `ClassicLivenessInterp`. **The sparse-backward shape never says what a fact is**: `raise_fact` takes the lattice element to merge, and `HasTop` is key-pinned on `DemandInterp` as an associated-type bound in the supertrait so elaboration keeps dialect rules from spelling it. The dense-backward state contract is `PointFacts` (a set of SSA values), required by the dense engine and the SCF dense frames. Effects per shape: `SparseForwardEffect`, `SparseBackwardEffect`, `DenseBackwardEffect`; engines: `ConcreteInterpreter`, `SparseForwardInterpreter`, `SparseBackwardInterpreter`, `DenseBackwardInterpreter`. `InterpDispatch<I>` is keyed on the engine alone — the dispatched key is always `I::Semantics`, so a stage can never be paired with a foreign key's rules. `DenseForwardShape` (typestate) has no key yet. `AbstractInterpreter` is the marker trait for lattice-valued engines. **Source layout** (public API is unchanged — everything re-exports through `lib.rs` plus the `dialect`/`engine` preludes): `core/` (chassis: `Interp`/dispatch/effects/frame protocol/`env` — the `EnvStore` container plus `Env`/`SSABinding`/error/linker/queries), `semantics/` (`keys.rs` + `shape.rs`), `facts/` (`anchor.rs`/`store.rs`/`topology.rs`), `fixpoint/` (convergence driver), `engines/` (`concrete/`, `sparse_forward/`, `sparse_backward/`, `dense_backward/`, each `interp.rs` + optional `frames.rs`).

**Dialects:**
- `kirin-cf`, `kirin-scf`, `kirin-constant`, `kirin-arith`, `kirin-bitwise`, `kirin-cmp`, `kirin-function`

**Derive Infrastructure:**
- `kirin-derive-toolkit` — Shared derive utilities (IR model, darling re-export, template system)
- `kirin-derive-ir` — `#[derive(Dialect, StageMeta)]` and IR property traits
- `kirin-derive-interpreter` — `kirin-interpreter` derive proc macros (`#[derive(Interpretable)]`, `#[derive(InterpDispatch)]`)
- `kirin-derive-prettyless` — `#[derive(RenderDispatch)]` (proc-macro)

**Rewrite:**
- `kirin-rewrite` — rule sets and the rewrite driver: matches pattern and native rules over the IR until a fixpoint
- `kirin-wildcard` — wildcard pattern dialect: patterns are IR in the matched dialects plus `wildcard.*` holes
- `kirin-derive-wildcard` — `#[rewrite_rule]` (proc-macro) building `PatternRule`s
- `kirin-database` — analysis database: owns the program, caches analysis results per key, computes what a pass requires, drops all results when a pass edits the IR

**Analysis:**
- `kirin-interval` — Interval domain for abstract interpretation
- `kirin-demand` — strong liveness: interprocedural per-SSA-value demand (`DemandAnalysis`, sparse backward; facts per reached callable context)
- `kirin-liveness` — classic per-point liveness (`DenseLiveness`, dense backward, intraprocedural)

**Diagnostics:**
- `kirin-layout` — opt-in layout and stage storage diagnostics (`IrLayout` slot sizes, `StageReport` arena slots and spilled lists); never a dependency of normal builds

**Testing:**
- `kirin-test-types` — Pure test type definitions (`UnitType`, `SimpleType`, `Value`)
- `kirin-test-languages` — Test language/dialect enums (`SimpleLanguage`, `ArithFunctionLanguage`, etc.)
- `kirin-test-utils` — Shared test helpers (`roundtrip`, `parser`, `lattice`, `rustfmt`)

## Derive Infrastructure Conventions

- **Darling re-export rule**: Derive crates that depend on `kirin-derive-toolkit` must use `kirin_derive_toolkit::prelude::darling` — never import `darling` directly. The workspace has multiple darling versions (0.20 via `bon`, 0.23 via `kirin-derive-toolkit`); a direct import may resolve to the wrong version.

- **Helper attribute pattern**: `#[wraps]` is a generic, bare helper for delegation and is shared by `Dialect` and `Interpretable`. `#[kirin(...)]` carries IR structural options, including `#[kirin(callable_body)]` on a direct definition's distinguished body field. `Dialect` derives `HasCallableBody` for every language: zero markers returns `None`, one `Block`/`CFG`/`DiGraph`/`UnGraph` marker selects that body, and wrappers delegate automatically. Do not infer callability from body ownership or require callable wrapper markers.

- **Boxed `#[wraps]` fields**: a `#[wraps]` field may be `Box<D>` (also `std::boxed::Box<D>`/`alloc::boxed::Box<D>`, nested boxes too); recognition is syntactic, so a type alias of a box is opaque and delegates to the alias itself. Every derive (`Dialect`, `HasParser`, `PrettyPrint`, `Interpretable`) delegates to `D`, and generated `From`/`TryProjectTo` take and return `D`, not `Box<D>`. Patterns over the enum still see the field as declared (`Box<D>`), so move out with `*inner`. `LiftProject` on an enum without `#[wraps]` follows the same rule. In the toolkit, `Wrapper::ty` is the delegated type and `Wrapper::field_ty` the declared one; `StatementContext::wrapper_binding`/`wrapper_binding_mut` are the `&self`/`&mut self` reborrows (delegation patterns opt in with `.mutable()`).

- **`#[wraps]` and `#[kirin(terminator)]` interaction**: A `#[wraps]` variant always delegates `is_terminator()` (and the other property traits) to the wrapped type, whether `#[wraps]` is per-variant or at enum level; a `#[kirin(terminator)]` on such a variant is ignored. Mark terminators on the inner type. For a wrapper that must answer differently from what it wraps, derive the `Dialect` traits individually and implement that one by hand (see `kirin_wildcard::PatternLanguage`).

- **Custom Layout for derive-specific attributes**: When a derive macro needs attributes beyond `StandardLayout` (which has `()` for all extras), define a custom `Layout` impl in that derive module. This keeps derive-specific attributes out of the core IR. Callable-body designation is shared IR structure, so it belongs in the common field metadata rather than an interpreter-specific layout.

- **Downstream crate path (`HasCratePath`)**: Each derive macro has its own crate path attribute — `#[kirin(crate = ...)]` is the IR crate, `#[chumsky(crate = ...)]` is the parser crate, `#[pretty(crate = ...)]` is the printer crate. These are independent. Implement `HasCratePath` on your `ExtraGlobalAttrs` and use `Input::extra_crate_path()` to resolve with a default.

- **Global-only fields in shared attribute namespaces**: When a derive's attribute namespace (e.g. `#[chumsky(...)]`) has fields that are global-only (like `crate`) but the same namespace is parsed at the statement/variant level, implement `Layout::extra_statement_attrs_from_input()` with a lenient intermediate struct (`#[darling(allow_unknown_fields)]`) that skips global-only fields. This keeps `FromVariant` strict — `#[chumsky(crate = ...)]` on a variant correctly errors — while tolerating it at the type level where both global and statement attrs share the namespace.

- **`#[kirin(...)]` attribute convention**: Use path syntax for `crate`: `#[kirin(crate = kirin_ir)]` not `#[kirin(crate = "kirin_ir")]`. Darling parses `syn::Path` and supports bare idents directly.

- **Auto-placeholder for `ResultValue` fields**: `ResultValue` fields without an explicit `#[kirin(type = ...)]` annotation automatically default to `ir_type::placeholder()`, where `ir_type` is the enum/struct-level `#[kirin(type = T)]` path. The derive adds `T: Placeholder` to generated builder and EmitIR where clauses automatically — dialect authors never write `+ Placeholder` on their struct definitions or interpret impls. Use explicit `#[kirin(type = expr)]` only when the result type is computed from other fields (e.g., `Constant`'s `#[kirin(type = value.type_of())]`).

## IR Design Conventions

- **Signature ownership**: Two signatures exist per function at a stage and they are different facts. The *interface* is owned by `StagedFunctionInfo` (provided by the `stage` declaration or the frontend; required by `staged_function()`). A *specialization's* signature is owned by its definition statement's `Signature<T>` field and read through `HasSignature`; `SpecializedFunctionInfo` stores no signature and `specialize()` takes none. A statement that declares no signature cannot define a specialization (`SpecializeError::MissingSignature`). `specialize()` checks two things: the parameter and return counts equal the interface's (`SpecializeError::InterfaceMismatch`), and the signature refines the interface under the dialect's semantics (`SpecializeError::NotARefinement`). Do not reintroduce a stored copy of a specialization's signature or a default/placeholder signature. `signature(stage)` returns an `Option` because nothing stops a rewrite from erasing or replacing an in-block definition statement; keeping the IR valid after rewrites is the validator's job, not the builder's.

- **Signature semantics belong to the dialect**: `Dialect::Signatures` names the `SignatureSemantics` a dialect's signatures follow, so every stage of that dialect agrees. `#[derive(Dialect)]` sets it from `#[kirin(signatures = ...)]` (a path; write generic arguments with a turbofish, e.g. `LatticeSemantics::<T>`) and defaults to `ShapeSemantics`, which declares no order on types: any specialization of the interface's shape fits, and dispatch is exact. A dialect whose types form a `TypeLattice` opts in to `LatticeSemantics`, under which a specialization fits when every parameter and return type is a subset of or equal to the interface's. `SignatureSemantics::refines(spec, interface)` (does a specialization fit?) is a different relation from `applicable(call, candidate)` (does a candidate serve a call?). `StagedFunctionInfo::all_matching` dispatches with the dialect's semantics and takes no semantics parameter. A hand-written `impl Dialect` must name `Signatures`.

- **Editing specializations**: all edits go through the builder (`stage.with_builder`'s `Builder`, or an owned `BuilderStageInfo`): `specialize()` adds one, `redefine_specialization` replaces one of equal signature, `invalidate_specialization` retires one whose replacement has a different signature, and `add_specialization_backedge` records a caller found after creation. The records expose no public mutators.

- **Block vs CFG**: A `Block` is a single linear sequence of statements with an optional terminator. A `CFG` is a control-flow-graph body: a container for multiple blocks (`LinkedList<Block>`). (The `CFG` type was originally named `Region` after MLIR, but in Kirin it is specifically the block-list CFG body — single-block bodies use `Block`, and graph-like bodies use `DiGraph`/`UnGraph`.) When modeling MLIR-style operations, check whether the MLIR op uses `SingleBlock` regions — if so, use `Block` in Kirin, not `CFG`. For example, MLIR's `scf.if` and `scf.for` have `SingleBlock` + `SingleBlockImplicitTerminator<scf::YieldOp>` traits, so `kirin-scf` correctly uses `Block` fields for their bodies.

- **The terminator is not linked into `BlockInfo::statements`**: A block's body is its non-terminator statements followed by at most one terminator. All of them have the block as `parent`, but only the non-terminators are chained through `prev`/`next`. `BlockInfo::statements` summarizes that chain (`tail` is the last non-terminator, `len` excludes the terminator); `BlockInfo::terminator` points at the terminator, whose `prev`/`next` are always `None`. So `Block::statements(stage)` never yields the terminator, and raw `Statement::next`/`prev` never reach it. To walk the whole body, use `Block::first_statement`/`last_statement` with `Block::next_statement`/`previous_statement`, which step across the terminator. Code that unlinks or splices statements must handle the terminator separately. This differs from Kirin 1.0 (Python), where the terminator is the last element of `block.stmts`.

## Interpreter Conventions

- **Current framework**: Interpreter work belongs in `kirin-interpreter`. Dialect-specific implementations live in `src/interpreter.rs` inside each dialect crate. The design doc is `docs/design/interpreter/index.md`; update it when the framework changes.

- **`Interp` is the engine driver; `Interpretable<I, Semantics>` is the dialect trait**: `Interp` exposes `Value`, `Error`, `Effect`, `Semantics` (a `SemanticKey`), and the current statement location (`stage()`/`statement()`/`index()`). Dialect rules receive the engine `interp` directly and are selected by a compile-time semantic key (`ForwardEval`, `StrongDemand`, `ClassicLiveness`, downstream keys), not by a runtime context object and never by a raw solver shape. One dialect type carries one rule per key without coherence conflicts — including two keys on the same shape; a new analysis adds a new key (declaring its shape) + effect algebra instead of adding cases to an existing effect.

- **Two-persona contract**: Dialect authors implement `Interpretable<I, ForwardEval>` and designate a callable definition's body with `#[kirin(callable_body)]`. A rule receives the engine `interp: &mut I` directly and uses the `interp.read`/`interp.write` helpers, which are **default methods on `SparseForwardInterp`** operating on the engine's current activation (`interp.index()`); forward rules bound `I: SparseForwardInterp` so they can return `SparseForwardEffect` as `I::Effect`, plus value-domain bounds on `I::Value`. Compiler authors compose language enums with derives, pick a value type, error type, engine, and linker; when needed, they can also opt into custom frame types or custom abstract policies. Imports come from `kirin_interpreter::dialect` and `kirin_interpreter::engine` respectively. Customizing traversal is part of the compiler-author surface, not a separate persona.

- **Statement dispatch**: Dialect statements implement `Interpretable<I, ForwardEval>` — specialized on the engine `I` and the `ForwardEval` semantic key. A forward rule (`I: SparseForwardInterp`) reads/writes SSA state through the `SparseForwardInterp` **default-method** helpers (`interp.read`, `interp.write`, `interp.read_many`, `interp.write_results` — which delegate to the engine's `Env<Anchor = SSAValue>` access at `interp.index()`; there is no `ForwardCtx`/`ValueContext` type) and returns `Result<I::Effect, I::Error>`, building `SparseForwardEffect`: atomic ops return `SparseForwardEffect::Next`; control ops return `Jump`/`Branch` (CFG edges), `Call`, `Yield`/`Return` (completions), or `Push` (run a sub-computation by pushing a dialect-owned frame, then bind its results). There is **no** framework "scope" type and no framework "explore alternatives" effect.

- **Dialects are engine-blind**: one `Interpretable` impl serves concrete execution and abstract interpretation; the value domain decides. Undecided conditions (`BranchCondition::is_truthy` / `ForLoopValue::loop_condition` returning `None`) are read in the rule and handed to the dialect's own frame, which rejects them under concrete execution and explores+joins under abstract. (`Branch` is the cf CFG analogue, driven by the engine's CFG frame.) Never write per-engine dialect impls — but a control dialect's *frame* may have distinct concrete/abstract forms, built per-engine through a dialect dispatch trait.

- **Ordinary vs control dialects (frame ownership)**: Ordinary dialects (arith, cmp, constant, bitwise, tuple, ordinary cf branch ops) implement statement-local semantics with the `SparseForwardInterp` helpers and **never see frames**. An ordinary statement whose semantics are not modeled yet may use `interp.conservative_fallback(self)` (⊥ if any operand is ⊥, else ⊤; sound only if the domain's ⊥ denotes no concrete value; abstract engines only, so it occupies the statement's one `ForwardEval` rule until concrete semantics replace it; errors on terminators and body-owning statements; calls pass its checks but need their own rule, or the callee is never analyzed). A dialect whose operations own *structured traversal* defines **dialect-owned frames** and pushes them with `SparseForwardEffect::Push`. The framework's `BlockFrame` / `AbstractBlockFrame` (single-block body walkers) are reusable **building blocks**, not framework-owned structured semantics — a dialect frame may build one to walk a chosen body, but the structured *decision* and result binding stay in the dialect frame.

- **SCF is the example**: `scf.if` → `kirin_scf::ScfIfFrame` (concrete) / `AbstractScfIfFrame` (abstract); `scf.for` → `ScfForFrame` / `AbstractScfForFrame`. Each is selected per engine through a dialect dispatch trait (`ScfIfDispatch`/`ScfForDispatch`) and returned as `SparseForwardEffect::Push`. The if frame owns picking the arm (concrete) or exploring both arms + joining (abstract); the for frame owns the loop-carried join/widen fixpoint. A language that uses SCF includes the corresponding SCF continuations in its private stack-item composition and owns the narrow `From<Scf*Frame>` conversions. SCF frames return themselves for local continuation and require only conversions for the child walkers they push; neither the dialect nor a member continuation constructs an enclosing enum variant. See `example/toy-lang`'s private concrete and dense stack-item enums and its current `ToyAbstractFrame` composition. (Future structured dialects follow the same ownership rule; only the existing SCF operations are implemented.)

- **Calling conventions are linkers**: `Linker<S>` resolves `Callee` relative to `lookup_stage` into `LinkTarget { stage, specialization }` and is passed to engines by value (`.with_linker(..)`). `SameStageLinker` is the default; `CrossStageLinker` routes calls to whichever stage has a live specialization, which is all that cross-language execution *and* cross-language analysis require. Body discovery is the getter `LinkTarget::body(program)`, which reads the specialization's authoritative definition at `target.stage` through IR's `HasCallableBody`. The specialization record remains authoritative; the getter avoids storing a redundant target/body pair. Built-in `CallServices::discover_body` implementations delegate to the getter, and custom implementations must preserve its lookup and error behavior; the trait does not enforce this relationship. Engines holding a program call the getter; `CallFrame` cannot reach one, so `CallServices` splits `resolve_callee` (identity) from `discover_body` (discovery). Linking selects identity; discovery reads structure; engines initialize their own boundary inputs. Policy must be a component (field), never a trait impl on an engine type.

- **Environments: one container, one capability**: `EnvStore<K, A, V>` (`core/env/store.rs`) is the storage container and owns *both* halves of environment identity — `context_indices: HashMap<K, EnvIndex>` and per-environment `FactStore<A, V>` fact maps (never flattened into one scope-qualified map). Its API is `alloc`/`get_or_allocate(K)`/`context_env`/`key`/`contexts`/`read`/`write`/`join`/`free`/`environment`. Invariants: `alloc` is always fresh and unkeyed; equal keys reuse one live environment; distinct keys isolate identical anchors; freed indices are never reused and `free` drops the context association (each environment remembers its own key, so this is O(1) — never scan); `write` assigns and never joins; `read` returns `Ok(None)` for an absent anchor and errors only on a dead `EnvIndex`, so **absence is distinguishable from invalidity**. Storage knows nothing about widening, dependencies, or scheduling. Analysis updates use `join` (absent is bottom; joining bottom stores nothing), which merges via `Lattice::join_assign` and returns whether the fact rose; the engine schedules dependents. All three abstract engines merge through `join`, except that constprop's block and function entries merge through its `WideningStrategy` (join, then widen by visits) and are then written. Constprop's store anchor is `SSAValue`; its return is context metadata, `ForwardContext { ret: Option<Product<V>>, callers }` (`None` = never returned, distinct from returning nothing): a reached `ret` joins into it slot by slot and, if it rose, reruns the callers. `Env: Interp` (`core/env/services.rs`) is the anchor-generic engine capability for *using* an environment: `type Anchor: LatticeAnchor`, with `env_read`/`env_write` accepting `Self::Anchor`. Keep the `LatticeAnchor` requirement. Each engine decides what an access *means* (concrete: unbound read is an error; sparse forward: absent is bottom, and a write joins). Forward engines pin `Anchor = SSAValue`; the access interface also supports `ProgramPoint` anchors. SSA positional binding lives on `SSABinding: Env<Anchor = SSAValue>`, blanket-implemented for every SSA-anchored environment. Its `bind_values` checks arity and writes through `env_write`; block-entry binding builds on it, so engine policy applies to bound values too. Binding does not require `SparseForwardInterp` or a forward statement-effect algebra. Two things stay off it: activation *lifetime* (`alloc_env`/`free_env` are on the sibling `CallServices`, because creating and retiring an activation is the call boundary's business) and summary-key *selection* (each sparse-forward analysis defines `K` through `SparseForwardAnalysis::summary_key`; the engine keeps `get_or_allocate` internal). Concrete execution uses `EnvStore<Infallible, SSAValue, V>` — an uninhabited key makes accidental sharing impossible. The layering is: analysis chooses context identity → `EnvStore` maps it to storage → `Env` gives an access meaning → the sibling `CallServices` supplies the lifetime primitives → `CallFrame` decides when they run → the fixpoint driver owns dependencies and the worklist. Centralized environment *storage*, deliberately without centralized call control. Each abstract engine's transfer records the facts that rose in a `changed` log, which the driver drains after each work item to schedule dependents; forward finds an SSA fact's dependents from the IR use list (`query::value_units`: the innermost reached unit around each use, skipping the defining unit), so it keeps no reader map; work items are `(EnvIndex, Body)` (`Body::Block` for a CFG block, `Body::DiGraph` for a graph).

- **Engines run frames; traversal lives in frames**: all frame-using engines share one driver loop, `drive_frames` (`core/frame.rs`), over the direction-neutral `Frame<I: FrameEngine, F = Self>` protocol — pop the top stack item, call `step_into`, and apply its `FrameEffect`, while owning no representation traversal itself. A reusable *member continuation* returns `Self` for `Continue` and `Push.parent`; the generic currently named `F` is only the configured representation of a differently typed pushed child. A private closed *frame stack item* enum is the composition root: it owns `From<Member>` conversions, exhaustively dispatches to members, and uses `FrameEffect::map_next` to wrap returned member state. `drive_frames` sees only the homogeneous stack-item type and requires it to use itself as its child representation. `FrameEngine` remains the minimal anchor (just a total `Error`), so this protocol is independent of forward evaluation. `ConcreteInterpreter` hides the framework-default concrete stack item; a language with additional continuations wraps `ConcreteInterpreterCore<.., FrameStackItem>` behind its own API. Sparse-forward currently exposes `StandardAbstractFrame` as its default composition pending the separate facade/core review. Dense backward uses `DenseBlockFrame` directly by default and a language-private stack-item enum when structured continuations coexist. Sparse backward's `DemandFrame` is already its complete homogeneous composition because it never pushes a differently typed child. Analysis crates remain a lattice plus an analysis definition, an engine and a composition choice (see `kirin-constprop`, `kirin-demand`, and `kirin-liveness`).

- **Call-body traversal is concrete configuration**: `CallFrame` owns the call convention (resolve, allocate the activation, enter, suspend, validate the completion, free exactly once, bind results) and delegates *only* which child continuation enters the callee body to `CallBodyTraversal<V, E, F>`. The private composition root selects the traversal as `T` in its `CallFrame<V, T>` stack-item variant; `CallFrame<V>` means `CallFrame<V, DefaultCallBodyTraversal>`. `CallRequest` carries no `T`; converting it into the configured stack-item attaches that compile-time choice. **Concrete execution only** — forward abstract interpretation summarizes calls (`AbstractCallFrame`) and maps a callable body to a `(EnvIndex, Body)` work item instead of descending, and the backward engines never walk callable bodies through a call frame. This traversal is not consulted for nested bodies: `scf.if`/`scf.for` and other structured operations keep choosing their own dialect continuations.

- **Engine capabilities are per-frame, not per-engine**: `core/frame.rs` splits the forward engine surface into component traits named after the *capability* they supply — `StatementDispatch: Interp` (dispatch a statement), `BlockQueries: Interp` (read-only block queries), `CFGQueries: BlockQueries` (`cfg_entry`), `DiGraphQueries: Interp` (`digraph_walk_plan`), `CallServices: Interp` (activation lifetime plus resolved-callable discovery; the `alloc_env`/`free_env` pair is kept whole because `CallFrame` consumes their pairing as a safety property — `CallFrame` still owns the *convention*). `Env: Interp` is the one capability defined elsewhere — `core/env/services.rs`, next to the `EnvStore` container it operates on. **`Env` and `CallServices` are independent siblings on `Interp`, neither a supertrait of the other** — "what does an access mean?" and "where do activations come from?" are different questions — so a frame needing both spells both: `CallFrame` is `I: CallServices + Env<Anchor = SSAValue>`. Do not re-couple them; `ForwardFrameEngine` therefore lists `Env<Anchor = SSAValue>` explicitly. **A member frame bounds only what it consumes** (`ScfIfFrame` needs just `FrameEngine<Error = E>`; `ScfForFrame` just `Env<Anchor = SSAValue>`) — which is why `alloc_env`/`free_env` must not migrate onto `Env`: that would make every read/write-only frame claim a lifecycle it never exercises. A stack-item composition's `Frame` implementation requires the union of its variants' member bounds, because one engine must be able to run every continuation admitted to that stack. `ForwardDataflowFrameEngine` extends only `Env<Anchor = SSAValue> + StatementDispatch + BlockQueries + DiGraphQueries` — an abstract engine summarizes calls and seeds work items, so it must **not** be made to inherit `CallServices` or `CFGQueries`. `tests/frame_engine_capabilities.rs` holds mock engines whose ability to compile is the regression test; widening a member frame's bound breaks it.

- **Naming rule for these traits**: `drive_frames` is the only *driver* at this layer (the frame-stack loop); `ForwardDriver`/`DenseBackwardDriver` are fixpoint-driver structs. Capability traits are named for what they supply, never `*FrameDriver` — do not reintroduce that suffix, and do not add compatibility aliases for it. `FrameEngine` = minimal contract for the generic frame stack; `ForwardFrameEngine`/`ForwardDataflowFrameEngine`/`DenseBackwardFrameEngine` = capability sets required by their corresponding families of computations; both build on the shared `StatementDispatch` and `BlockQueries` rather than redeclaring them (`DenseBackwardFrameEngine` adds only the backward-walk queries and the dense point state), and frames carry their environment `index` for `run_statement`. The `*Queries` traits must stay **read-only** and require only `Interp`: block-entry binding lives on the crate-private `BlockBinding: SSABinding + BlockQueries` so no query trait's name hides a store mutation. Binding into an explicitly named activation is `SSABinding::bind_values(index, slots, values)`; `SparseForwardInterp::write_results` is the dialect-facing current-activation helper. Names describe the operation, not the `Product` container.

- **`StatementDispatch` vs `InterpDispatch`**: opposite directions. `InterpDispatch<I>` is implemented by a *stage/language* to route a statement to its dialect rule. `StatementDispatch` is implemented by the *engine* and is what a frame calls: it stashes the current location (`stage`/`statement`/`index`) for the rule to read back through `Interp`, then delegates to `InterpDispatch`.

- **Customizing traversal**: Every member continuation and stack-item composition implements the same three methods (`step_into`/`resume_done_into`/`resume_into`). A reusable member returns `FrameEffect<Self, Completion, F>`, where `F` is its configured child representation; a stack-item enum dispatches to the member and maps `Self` into the matching variant. Concrete and language-specific compositions list their admitted framework/dialect continuations explicitly, provide narrow conversions from the member continuations or entry requests they accept, and keep the stack-item enum private where the public engine API permits. Callable-body walker selection remains the separate `CallBodyTraversal` configuration seam; structured dialects may push dialect-owned frames through `SparseForwardEffect::Push`; ordinary dialects never name frame types. Each sparse-forward analysis defines its summary key through `SparseForwardAnalysis`. Entry merges use the separate `WideningStrategy` contract. Constprop uses full abstract argument tuples, admitted through the shared per-target `SummaryBudget` (64), as demand does for output requests.

- **Stage dispatch**: stage enums add `#[derive(InterpDispatch)]` next to `StageMeta`/`ParseDispatch`; single-language programs get a blanket impl. `InterpDispatch<I>` is keyed on the engine alone; the dispatched key is always `I::Semantics`. The engine sets its current location then passes itself to dispatch, which forwards to the matching `Interpretable` rule. Engine-independent structural queries, including callable-body discovery, go through `StageQuery`; derived dialects with no callables satisfy it too.

- **Products and multi-result**: `kirin_ir::Product<T>` is the framework packet for call/block/branch arguments, function returns, and SCF yields. `HasProductValue` is only for value domains that expose an explicit tuple runtime value (the tuple dialect); it is not needed for ordinary multi-result plumbing. `Signature::rets` is the type-level packet (`Product<T>`, one type per returned value; text `-> T, U`, no arrow for no returns): it is not an element of the type lattice, so no lattice needs a tuple type for multiple returns. `-> T, U` and a single tuple-typed return are different signatures and never convert implicitly; a language whose multi-return is sugar over an explicit tuple keeps one return. Engines never read the signature — arity comes from `ret` operands and call result slots, and a mismatch is a `ProductArityMismatch`.

- **Derive naming rule**: every interpreter derive is named after the trait it implements (`Interpretable`, `InterpDispatch`). Do not add derives whose names are not trait names.

- **Function dialect naming**: `kirin_function::Function<T>` is the standard function statement. New code should use `Function<T>` with its derived `HasCallableBody` and `SparseForwardEffect::Call`/`SparseForwardEffect::Return`.

- **Reading results: `AnalysisResults`**: every abstract engine's `analyze` (and `analyze_by_name`/`analyze_by_symbol`) consumes the engine and returns an owned `AnalysisResults<K, A, V, Sem>` (`engines/results.rs`): the result of exactly one analysis, holding no engine and no `Program` borrow, so it stays readable after the program is edited or dropped. `AnalysisResults` has no `analyze`, so an analysis is always fresh and has one root; analyzing another root takes another engine. All three engines return this one struct, built through the public `AnalysisResults::new` so a downstream engine returns the same type, and every read is an ordinary method on it with one body; there is no results trait, so readers import nothing to call them. A *context* is one analyzed copy of a callable under specific boundary facts (`K` is the analysis's summary key for the sparse engines and the `LinkTarget` for liveness). Per context: `root`, `contexts`, `callable_of(ctx)` (identity: which `LinkTarget` the context is a copy of), `fact(ctx, anchor)`/`facts(ctx)` (data; absent is bottom), and `response(ctx)` — what the context answers its caller: constprop's return product (`None` = no return reached, distinct from an empty product), demand's entry-parameter facts, and `None` for liveness, which follows no calls. Per callable: `callables`, `contexts_of`, `joined_fact`, `joined_facts`, `joined_response`; and per stage, `joined_fact_at(stage, anchor)`, for a reader that does not know the anchor's callable (anchors are allocated per stage, so the stage is part of the key) — joins over the contexts **reached from the root**, computed on request and never stored; they claim nothing about callers the analysis did not visit. `AnalysisResults` owns the root, the moved fact store, each reached context's callable and response (computed once when `analyze` finishes), and the callable → environments and stage → environments indexes (`by_callable`, `by_stage`), which `contexts_of` and `joined_fact_at` read, so a per-callable or per-stage query never scans other callables' or stages' contexts. The root is a handle to one context, not a third level of facts. `analyze` returns no boundary product: read `response(root)`. Do not add per-engine result structs, result-copying snapshots, or free `analyze_*` functions; the analysis crates export only a lattice, an analysis definition or its summary key, and an engine alias. Keep every per-context query keyed by context (a context is a query key and `response`/`facts` its value), so a later query-based engine changes the implementation, not this API.

- **Backward analyses (implemented)**: liveness ships as **two** analyses, both real framework clients: strong liveness in `kirin-demand` and classic per-point liveness in `kirin-liveness`; neither crate depends on the other. *Strong liveness* (`DemandAnalysis`, `StrongDemand`) is interprocedural per-SSA-value demand: facts are keyed `(EnvIndex, SSAValue)` in the transfer's `EnvStore`, one environment per `DemandSummaryKey` (resolved callable plus output-demand product, with one shared summary after 64 admitted requests per target), and work items are `(EnvIndex, Statement)`. Rules dispatch on `SparseBackwardTransfer`, as forward and dense rules dispatch on their transfers. When a fact rises (`EnvStore::join` returns `true`), the driver reruns the statements that translate it (defining statement, predecessors' terminators, or graph-port owner); the one registered dependency is callee parameter fact → the caller's call statement (`DemandCallers`, the driver's store slot), registered when a call rule returns `SparseBackwardEffect::Call`, even for bottom reads. Ordinary dialects are a one-liner (`interp.demand_uses_if_observable(self)` on `DemandInterp` — purity-aware via `IsPure`). Roots are requested outputs, control roots (`cf.cond_br`/`scf.if` conditions, `scf.for` bounds), and impure ordinary statements — **not** returns or calls: `ret` declares operand `i` as output `i` during discovery (`declare_return`) and a requested output merges directly into those operands, and calls activate only through demanded results (the `Call` effect), so ignored/zero-result calls demand nothing (demandedness only, no effect preservation). Selecting a context allocates its environment at once, so callers can register on its parameters; the context is discovered once, on activation (recorded before its scan, which skips nested callable definitions; its metadata exists only once discovered, and entry parameters are read from the IR); discovery is applied after the activating work completes, so rule dispatch never re-enters. SCF needs no heterogeneous continuation stack (loop-carried demand converges on the value worklist; the SCF rules use `block_params`/`terminator_args` queries). *Classic per-point liveness* (`DenseLiveness`, `ClassicLiveness`) is the textbook kill-defs/gen-all-uses transfer over block walks (`DenseBlockFrame`, `absorb_edges` maps successor live-ins across edges with pass-through for dominated direct cross-block uses). Each `analyze` solves one callable in one `EnvStore<LinkTarget, ProgramPoint, V>` environment on the transfer; work items are `(EnvIndex, Body::Block(block))`; every recorded point joins into the environment (a recorded bottom point stays present), and a rise of `BlockEntry(b)` reruns the predecessors registered when their walk read it (`DenseReaders`, the driver's store slot). Results are read through `AnalysisResults` with the analyzed `LinkTarget` as the only context (`fact(root, point)`); SCF owns dense member continuations (`DenseScfIfFrame` arm join, `DenseScfForFrame` loop fixpoint), and a language-private stack-item enum composes them with `DenseBlockFrame` through narrow `From<Member>` conversions (see toy-lang's `ToyDenseBackwardFrame`). Filtering a dense set by demand drops values no root needs, but only over-approximates per-point strong liveness: a value can be live at a point through a faint use while its demand comes from another use. CFG topology (blocks incl. nested bodies, feeders) comes from `StageQuery` actions — enumeration only; use/def/edge-arg *semantics* stay in dialect rules. One dialect carries one rule per semantic key without coherence conflicts, and two keys can share one shape — the shipped dialects (each carrying `ForwardEval` + `StrongDemand` + `ClassicLiveness` rules) are the living evidence. Dense point-observation ownership and the adequacy of block owners/body coverage are explicitly deferred architecture questions, not claims established by the current composition.

## Chumsky Parser Conventions

- **Single lifetime `HasParser<'t>`**: All parser traits use a single lifetime `'t` (the input text lifetime). The old two-lifetime system (`HasParser<'tokens, 'src>`) has been collapsed. `HasDialectParser<'t>` has two items: the `Output` AST (which implements `HasRegions`) and `namespaced_parser(namespace)`.

- **Bodies are deferred, nesting is iterative**: a statement parser never parses its bodies' statements; it captures each braced body as an `ast::Region` (`braced_region`/`ordered_region`). `parse_ast` parses regions with an explicit worklist and returns `ast::Parsed` (root + region contents, derefs to the root). Emission (`HasParserEmitIR::emit_parsed`) walks the nesting children-first with an explicit stack: a dialect's `open_body` emits a body header, `emit_output` receives the finished `Bodies`. Each parse sees its tokens with nested bodies folded to their braces (`traits/source.rs`), so parsing is linear; a parse that leaves a folded group uncaptured or errors is redone without folding. A CFG's braces (opening with a block label) and a callable's braces around a tagged body (opening with `block`/`digraph`/`ungraph`), both ending with `}`, stay unfolded, because they are parsed in place. In a derived format, `{{`/`}}` may only sit right around a body projection. Printing memoizes statements in post order. Never reintroduce recursion through the language parser, the emit path or `print_statement`, and never grow the stack (`stacker`). Every body projection sits directly inside `{{ .. }}`, and literal braces appear nowhere else; an ordered body's tail before `:yields` is one or more literal tokens, holds no SSA name and is not a lone `,`; it is the only separator between its statements and yields, and the exit is split off the end of the body. See `docs/plans/deferred-bodies.md`.

- **`ParseEmit<L>` for text parsing APIs**: `ParseStatementText` and `ParseProgramText` require `L: ParseEmit<L>`. Three implementation paths: (1) `#[derive(HasParser)]` generates it automatically, (2) implement `SimpleParseEmit` marker for non-recursive dialects to get a blanket impl, (3) implement `ParseEmit` directly for full control. The derive-generated impl delegates to internal `HasParserEmitIR<'t>` (not in the public API) because GAT projection normalization requires a concrete lifetime parameter.

- **`ParseDispatch` for program parsing**: Multi-dialect program parsing uses `ParseDispatch` (a monomorphic dispatch trait) instead of HRTB-based `SupportsStageDispatchMut`. Add `#[derive(ParseDispatch)]` alongside `#[derive(StageMeta)]` on stage enums. Single-dialect programs (`Program<StageInfo<L>>`) get a blanket `ParseDispatch` impl. Zero HRTB in the dispatch chain.

- **`#[wraps]` works with CFG/Block-containing types**: Dialect types that contain `CFG` or `Block` fields (e.g., `Lambda`, `Function`, SCF operations) can be composed via `#[wraps]` + `HasParser`. See `example/toy-lang/src/language.rs` where `Lexical` (contains `Function` with a CFG body and `Lambda` with a CFG body) and `StructuredControlFlow` (contains `If`/`For` with Block fields) are both used with `#[wraps]`.

- **`Ctx` default parameter for unified traits**: When the same trait method needs extra context for some implementors (e.g., `CompileStage` for `Program`) but not others (e.g., `StageInfo`), use a default type parameter `Ctx = ()` on the trait. Pair with a blanket `Ext` trait that erases the `()` arg for ergonomic call sites. See `ParseStatementText<L, Ctx>` / `ParseStatementTextExt<L>`.

## Test Conventions

- **Roundtrip tests** (parse → emit → print → compare) go in workspace `tests/roundtrip/<dialect>.rs`
- **Unit tests** for internal logic go inline in the crate (`#[cfg(test)]`)
- **Codegen snapshot tests** go inline in `kirin-derive-chumsky`
- **IR rendering snapshots** go inline in `kirin-prettyless`
- **New test types** (type lattices, values) go in `kirin-test-types`
- **New test dialects** (language enums, stage enums) go in `kirin-test-languages`
- **New test helpers** (roundtrip, parse, fixture builders) go in `kirin-test-utils`
