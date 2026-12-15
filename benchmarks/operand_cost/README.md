# Cost of generated IR access

Compares the IR access and builder code that `#[derive(Dialect)]` generates
with handwritten Rust over the same composed enum. Results are in
[`results/`](results), one directory per measurement with its commit, host
and toolchain.

## Run

Run from the repository root. For a single smoke run use
`cargo +1.98.0 bench --bench operand_cost -- 4096 0`. To repeat, select an
available CPU or omit taskset. Python 3 uses only the standard library.

```sh
# Optional on Linux, for separate allocation snapshots
export JEMALLOC=/usr/lib/x86_64-linux-gnu/libjemalloc.so.2
taskset -c 6 python3 benchmarks/operand_cost/run.py 4096 32000
```

The runner builds once in release mode and saves raw totals and repetition
counts to `target/operand-cost`. Sizes must be positive multiples of 16.
Each process rotates the case and kernel order. Each pair warms up and
calibrates a common repetition count so that every sample takes at least
500 µs, alternates which side goes first, and records seven paired groups.
Output reports the median of eight process medians per side, their ratio,
the number of processes where the subject was faster, and a verdict.

A row is `noise` when the ratio is within 5% of 1 or the subject neither won
nor lost all eight processes. Do not report a `noise` row as a difference:
code layout and machine load move results by that much. `cargo test` runs
`rust/tests.rs`, which checks that every pair computes the same result.

## Comparisons

Each row times a *subject* against a *control*:

| Rows | Subject | Control | Measures |
| --- | --- | --- | --- |
| `inputs`, `definitions` and their `_for_each` forms | generated `arguments()` | handwritten external iterator | cost of the generated iterator |
| `inputs_callback`, `definitions_callback` | handwritten external iterator | handwritten callback | cost of an external iterator over a callback |
| `outputs` | generated `results()` | direct field match | cost of the generated iterator |
| `dispatch` | generated `is_terminator` | handwritten wrapper match | delegation cost |
| `blocks` | public statement iterator | following head and next | iterator cost |
| `build` | generated `op_add` | handwritten result and statement allocation | builder cost |
| `container` | derived single `Vec` field | its native iterator | iterator cost |

The handwritten iterator `Operands` is one flat enum over pairs, slices and
the conditional branch layout. It yields `&SSAValue` like
`HasArguments::Iter` and, like the generated iterators, overrides `next`
but not `fold`. The generated iterator nests a wrapper enum around
per-dialect iterator enums. A gap between generated and handwritten
external iterators is therefore the cost of that code shape. A gap between
the handwritten iterator and the callback is the cost of external
iteration, which a generated iterator cannot avoid.

The handwritten controls name every variant of `Arith`, `ControlFlow` and
`Extra`, not only those the fixture builds. `Arith` and `ControlFlow` are
`#[non_exhaustive]`, so each match also needs a wildcard arm. No existing
variant reaches it.

## Work

- Chain and DAG use adds. The DAG samples two earlier values with replacement
  from a growing list starting with two arguments (LCG seed 715).
- Mixed repeats add, subtract, literal and a call-like variadic operation.
  CFG uses the same mix with two forwarded values every 16 operations.
  All walks include the separately stored branch or return terminator.
- Both sides use the same composed enum, statement slots and SSA entries.
  Definitions additionally look up each SSA kind and check for an add
  producer. Input and definition kernels have `for` and
  `.copied().for_each(...)` forms.
- Build constructs a chain of adds in a fresh builder, without blocks or
  finalization, so the add path is the only work besides allocating and
  dropping the builder's arenas.
- The container kernel sums IDs at lengths 0, 1, 4 and 16.
- Before measuring, verify both stages, compare operations, result kinds,
  types, uses and ordered fields, and check each pair's count and rolling
  checksum. Parsing and validation stay outside walk timers.

With JEMALLOC set, separate untimed processes compare an empty process,
a live fixture, and the same fixture after eight repetitions of every
generated (`auto`) or handwritten (`hand`) kernel. They read allocated
bytes and cumulative allocation counts at exit, with thread caches disabled
and one arena. These are allocator-specific retained bytes, excluding peak
usage.
