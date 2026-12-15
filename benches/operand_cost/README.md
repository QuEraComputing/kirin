# Cost of generated IR access

Run from the repository root. For a single smoke run use
`cargo +1.98.0 bench --bench operand_cost -- 4096 0`. To repeat, select an
available CPU or omit taskset. Python 3 uses only the standard library.

```sh
# Optional on Linux, for separate allocation snapshots
export JEMALLOC=/usr/lib/x86_64-linux-gnu/libjemalloc.so.2
taskset -c 6 python3 benches/operand_cost/run.py 4096 32000
```

The runner builds once in release mode and saves raw totals and repetition
counts to `target/operand-cost`. Sizes must be positive multiples of 16.
Each process rotates the case and kernel order. Each pair warms up and
calibrates a common repetition count, alternates which implementation goes
first, and records seven paired groups. Output reports the median of eight
process medians per implementation, their ratio and the number of processes
where the generated path was faster. These measurements are for inspection.
Small differences can move with code layout or machine load.

## Work and controls

- Chain and DAG use adds. The DAG samples two earlier values with replacement
  from a growing list starting with two arguments (LCG seed 715).
- Mixed repeats add, subtract, literal and a call-like variadic operation.
  CFG uses the same mix with two forwarded values every 16 operations.
  All walks include the separately stored branch or return terminator.
- Both paths use the same composed enum, statement slots and SSA entries.
  Inputs and outputs compare generated iteration with direct field access
  on the fixture variants. Definitions additionally look up each SSA kind
  and check for an add producer. Both input and definition kernels include
  `for` and `.copied().for_each(...)` consumers to distinguish repeated next
  calls from full consumption via fold when an iterator specializes it.
  Dispatch compares the generated terminator
  property with a handwritten wrapper match calling the same inner methods.
  Blocks compare the public statement iterator with following head and next.
  Both use the public CFG block iterator.
- Build compares the add builder with explicit result allocation and
  statement insertion. Both include identical block assembly, finalization,
  reverse uses and destruction. Shared work can dilute a local difference.
  Only the add path varies. Mixed and CFG use the same manual construction
  for their other variants. The separate container kernel sums IDs through
  a derived single Vec field or its native iterator at lengths 0, 1, 4 and 16.
- Before measuring, verify both stages, compare operations, result kinds,
  types, uses and ordered fields, and check each pair's count and rolling
  checksum. Parsing and validation stay outside walk timers.

## Baseline

Rust 1.98.0 release, AMD EPYC 9R14 CPU 6, on rust at `a0f2ee974`.
Numbers are µs per full pass at 4,096 payload operations, generated / hand.

| Kernel | Chain | Random DAG | Mixed | Mixed CFG |
| --- | ---: | ---: | ---: | ---: |
| Inputs (for) | 41.58 / 10.95 | 41.51 / 10.82 | 31.24 / 11.54 | 35.67 / 19.40 |
| Inputs (for_each) | 40.52 / 10.93 | 40.36 / 10.81 | 30.87 / 11.54 | 34.78 / 19.41 |
| Outputs | 10.50 / 10.74 | 10.39 / 10.53 | 11.01 / 10.79 | 17.95 / 17.98 |
| Dispatch | 10.23 / 10.25 | 10.11 / 10.10 | 10.17 / 10.19 | 17.08 / 17.11 |
| Blocks | 10.28 / 10.09 | 10.08 / 9.97 | 10.02 / 9.99 | 12.84 / 12.13 |
| Definitions (for) | 53.76 / 22.53 | 63.58 / 37.54 | 41.55 / 20.23 | 53.23 / 36.33 |
| Definitions (for_each) | 47.98 / 22.63 | 60.94 / 37.57 | 38.34 / 20.32 | 49.80 / 36.12 |

Building and dropping the chain took 1.974 / 1.977 ms. Vec sums for 16
IDs took 2.22 / 2.70 ns. At 32,000 operations the input cost ratios for
the for loop were 3.85×, 3.85×, 2.78× and 1.62× in column order.
The generated operand path lost all eight pairs on each input at both sizes. This isolates a cost of
operand enumeration in this composition. Other enums, iterators and compiler
versions can produce different code.

With JEMALLOC set, separate untimed processes compare an empty process,
a live fixture, and the same fixture after eight repetitions of all seven
walks. We read allocated bytes and cumulative allocation counts at exit,
with thread caches disabled and one arena. These are allocator-specific
retained bytes, excluding peak usage. At 4,096 operations both paths matched.

| Case | Live bytes | Setup allocations | Extra walk allocations |
| --- | ---: | ---: | ---: |
| Chain | 2,721,088 | 104 | 0 |
| DAG | 2,815,264 | 1,972 | 0 |
| Mixed | 2,737,472 | 1,128 | 0 |
| CFG | 2,830,640 | 7,247 | 0 |
