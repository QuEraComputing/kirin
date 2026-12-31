# Part IV - Type System & Abstract Interpretation

> Part of the [Rust Interpreter Formalism](index.md).

This part keeps both styles: lattice shorthand for analysis arguments and
concrete API references for the current `AbstractInterpreter` implementation.

## Reading Recipe

- **Formal read:** Read lattice/order claims (`⊑`, join/widen, fixpoint) as obligations on abstract domains and merge behavior consumed by the interpreter.
- **API read:** Inspect `crates/kirin-ir/src/{comptime.rs,lattice.rs}` for domain
  interfaces, `SparseForwardAnalysis` for summary identity, and
  `WideningStrategy` for entry merging.

## IV.0 Symbol-to-code mapping

| Formal symbol / concept | Rust type / trait / function | Code |
| --- | --- | --- |
| Compile-time type universe | `CompileTimeValue` | [`crates/kirin-ir/src/comptime.rs`](../../../crates/kirin-ir/src/comptime.rs) |
| Value-to-type relation | `Typeof<Ty>` | [`crates/kirin-ir/src/comptime.rs`](../../../crates/kirin-ir/src/comptime.rs) |
| Placeholder type marker | `Placeholder` | [`crates/kirin-ir/src/comptime.rs`](../../../crates/kirin-ir/src/comptime.rs) |
| Lattice operations | `Lattice` | [`crates/kirin-ir/src/lattice.rs`](../../../crates/kirin-ir/src/lattice.rs) |
| Bottom element | `HasBottom` | [`crates/kirin-ir/src/lattice.rs`](../../../crates/kirin-ir/src/lattice.rs) |
| Top element | `HasTop` | [`crates/kirin-ir/src/lattice.rs`](../../../crates/kirin-ir/src/lattice.rs) |
| Widening operator | `Widen` | [`crates/kirin-ir/src/lattice.rs`](../../../crates/kirin-ir/src/lattice.rs) |
| Call-summary identity | `SparseForwardAnalysis::summary_key` | [Analysis contract](../../../crates/kirin-interpreter/src/engines/sparse_forward/analysis.rs) |
| Entry merge and widening | `WideningStrategy::merge` | [Analysis contract](../../../crates/kirin-interpreter/src/engines/sparse_forward/analysis.rs) |
| Forward abstract engine and entry point | `SparseForwardInterpreter::analyze_by_name` | [Sparse-forward engine](../../../crates/kirin-interpreter/src/engines/sparse_forward/interp.rs) |
| Constprop analysis crate | `kirin-constprop` | [`crates/kirin-analyses/kirin-constprop/src/lib.rs`](../../../crates/kirin-analyses/kirin-constprop/src/lib.rs) |
| Interval analysis crate | `kirin-interval` | [`crates/kirin-interval/src/lib.rs`](../../../crates/kirin-interval/src/lib.rs) |

## IV.1 Separation of Concerns

Current Kirin separates:

1. **Compile-time IR type metadata** (`L::Type` on SSA info/signatures)
2. **Runtime abstract interpretation domain** (`I::Value` in `AbstractInterpreter`)

They may be related in a specific analysis, but are not the same framework type.

## IV.2 Compile-Time Type Layer

Compile-time type model is dialect-defined (`CompileTimeValue`) and threaded via
IR construction, signatures, and operation metadata. This layer supports parsing,
printing, signatures, and lowering decisions.

This formalism does not assume a single global HM-style type inference pass in
the interpreter engine.

## IV.3 Abstract Domain Requirements

`AbstractInterpreter` currently requires:

- `V: Clone + PartialEq + Widen + HasBottom`
- `E: From<InterpreterError>`

`HasBottom` promises only a least element; it does not say what ⊥ means. The
engines need no more: they read an absent fact as ⊥ and raise facts from
there, which is sound for any monotone, sound transfer. A rule that is strict
in ⊥ (a ⊥ operand gives a ⊥ result) needs more: ⊥ must denote no concrete
value (γ(⊥) = ∅, "unreached"). The in-tree domains (`kirin-constprop`,
`kirin-interval`) satisfy this and make their own operations ⊥-strict, and
`SparseForwardInterp::conservative_fallback` assumes it for any domain it runs
on. A domain whose ⊥ is a reachable value (for example `Untainted` in a
two-point taint lattice `Untainted ⊑ Tainted`) is still a valid domain, but it
must not use the fallback.

The sparse-forward analysis defines summary identity through
`SparseForwardAnalysis` and supplies entry merging through `WideningStrategy`.
Constprop uses `JoinThenWiden`, which joins the first three merges and widens
on later visits. The engine allocates and schedules work using the keys the
analysis supplies.

## IV.4 Soundness Shape

Dialect rule soundness obligation:

- concrete transfer over-approximated by abstract transfer on corresponding
  abstract values

Because dialect code is generic over `I: Interp`, the same rule body executes on
abstract values; soundness depends on domain operations (`join`, `widen`,
branch-condition traits, loop-condition traits), not duplicated dialect logic.

## IV.5 Three Engine-Owned Fixpoints

Abstract engine convergence relies on:

1. **CFG fixpoint**:
   - block input states joined across incoming edges
   - widening after configured number of merges
2. **Structured scope fixpoint**:
   - loop scopes re-enter with merged/widened entry products until stable
3. **Interprocedural summary fixpoint**:
   - per-summary-key entry/return products joined over call graph until stable

These are all engine responsibilities; dialects only provide one-step `Effect`.

## IV.6 Undecided Control and Precision

When value domain cannot decide:

- CFG condition -> `Effect::Branch`
- structured condition -> `Effect::EnterAny`
- loop hook condition -> `ScopeStep::RepeatOrFinish`

Concrete engine rejects these; abstract engine explores alternatives and joins
results. Precision depends on domain + merge behavior, not on dialect duplication.

## IV.7 Domain Examples (In-Tree)

- const-propagation style domain (`kirin-constprop`)
- interval domain (`kirin-interval`)
- test lattices (`kirin-test-types`)

Constprop uses a distinct summary for each resolved target and abstract
argument tuple, up to 64 tuples per target. New tuples beyond the budget
merge into a shared summary for that target.

### Recursive summaries

Distinct argument tuples preserve precision for both recursion shapes:

- **Linear recursion — factorial.** `factorial(Const(5))` unfolds
  `5 → 4 → 3 → 2 → 1` under five distinct keys; each level folds its callee's
  return back exactly, yielding `Const(120)`. See
  [`example/toy-lang/programs/factorial.kirin`](../../../example/toy-lang/programs/factorial.kirin)
  (test `constprop_source_recursive_factorial`).
- **Overlapping-subproblem recursion — fibonacci.** `fib(n)` calls both
  `fib(n-1)` and `fib(n-2)`, so the call graph is a DAG in which `fib(k)` is
  reached along many paths. Per-constant summary keys memoize each `fib(k)`
  once, so the analysis is both *precise* (`fib(Const(10)) = Const(55)`) and
  *non-explosive* — the shared summaries are what stop the two call sites from
  re-deriving every subproblem. See
  [`example/toy-lang/programs/fibonacci.kirin`](../../../example/toy-lang/programs/fibonacci.kirin)
  (test `constprop_source_recursive_fibonacci`).

On unknown input, recursive calls with the same abstract arguments reuse the
same key. A rise in that summary schedules its callers, including a recursive
caller in the same summary. Overflow bounds the number of summaries even when
recursion keeps producing new tuples.

Any new domain should document:

1. partial order and join/widen behavior
2. `bottom` meaning (whether ⊥ denotes no concrete value; see IV.3) and
   unbound-read interpretation
3. branch/loop decision semantics (`Option<bool>`-style traits)
4. convergence argument under configured analysis context/merge behavior
