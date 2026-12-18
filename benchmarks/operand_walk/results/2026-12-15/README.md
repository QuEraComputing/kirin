# Operand-walk measurements — 15 December 2026

Superseded for walk timings by [16 December](../2026-12-16/README.md), which
uses the pinned Rust 1.98.0 and separate walk kernels.

Revisions: baseline `a0f2ee974` (`rust` before the operand-iterator work),
`488f8bf5b` (iterator inlining and `fold` for immutable `arguments()`, by-value
Statement/SSA diagnostics), and `82a76a06e` (the same, with `fold`, `size_hint`
and `#[inline]` forwarded for every derived field iterator).

Host: AMD EPYC 9R14, 32 logical CPUs, shared with other builds. Rust: rustc
1.100.1, release build. Command:

```sh
python3 benchmarks/operand_walk/compare.py a0f2ee974 488f8bf5b 82a76a06e \
  --rounds 8 --cpu 7 --output rows.jsonl -- --sizes 256,4096,32000
```

Every build ran pinned to CPU 7, eight rounds with rotating build order. Each
cell is the median of eight per-round medians of five ≥20 ms groups. All rows
are in [rows.jsonl](rows.jsonl).

### Typed walk, size 4,096 (µs per walk)

| Workload | Baseline `a0f2ee974` | PR `488f8bf5b` | This change `82a76a06e` |
| --- | ---: | ---: | ---: |
| Addition chain | 28.8 | 26.5 | 26.4 |
| Mixed dialects | 61.5 | 34.3 | 34.4 |
| Mixed with CFG branches | 78.2 | 41.8 | 41.9 |
| Random SSA dependencies | 45.8 | 43.9 | 44.1 |

### Generic `for` walk, size 4,096 (µs per walk)

| Workload | Baseline `a0f2ee974` | PR `488f8bf5b` | This change `82a76a06e` |
| --- | ---: | ---: | ---: |
| Addition chain | 96.5 | 47.6 | 47.1 |
| Mixed dialects | 79.7 | 38.4 | 38.1 |
| Mixed with CFG branches | 96.2 | 46.6 | 46.7 |
| Random SSA dependencies | 127.6 | 60.7 | 60.9 |

### Generic `for_each` walk, size 4,096 (µs per walk)

| Workload | Baseline `a0f2ee974` | PR `488f8bf5b` | This change `82a76a06e` |
| --- | ---: | ---: | ---: |
| Addition chain | 59.0 | 35.1 | 34.8 |
| Mixed dialects | 48.0 | 31.5 | 31.5 |
| Mixed with CFG branches | 57.2 | 40.8 | 40.8 |
| Random SSA dependencies | 72.6 | 51.1 | 50.6 |
## Summary over all 36 workload/size/walk cells

- `82a76a06e` beat the baseline in 288/288 paired rounds. The median per-round
  ratio was 0.564; per-cell medians ranged from 0.449 to 0.992. The two
  workloads dominated by direct field reads (typed addition chain and typed
  random graph) gain least.
- `82a76a06e` against `488f8bf5b`: 168/288 paired wins, median ratio 0.998,
  per-cell medians between 0.980 and 1.010. Extending `fold`/`size_hint`/
  `#[inline]` to the other field iterators is neutral for operand walks.

## Rejected variant: every ID passes itself by value on a failed lookup

A `Copy` bound on `GetInfo`, letting the default `expect_info` pass every ID
(including `Block`) by value to the cold panic helper, was measured in the same
way on adds/mixed/random at 4,096 and 32,000. On top of `82a76a06e`'s iterator
changes it lost 48/48 paired `for` rounds, 2.1-4.6% slower per cell, and was
neutral on `for_each` and typed walks. It was not adopted.

## Code size and build time (toy-lang)

`cargo build --release --locked -p toy-lang` after touching
`crates/kirin-ir/src/lib.rs`, so every Kirin crate rebuilds with warm external
dependencies:

| Revision | Rebuild (s) | Binary (bytes) | `.text` (bytes) |
| --- | ---: | ---: | ---: |
| `a0f2ee974` | 17.7 | 5,188,200 | 2,712,374 |
| `488f8bf5b` | 18.3, 19.7 | 5,176,896 | 2,705,270 |
| `82a76a06e` | 17.7, 17.6 | 5,176,968 | 2,705,270 |

Inlining the derived iterators shrinks toy-lang's `.text` by 0.26% and does not
measurably change rebuild time; widening it to every field iterator adds 72
bytes to the binary and none to `.text`.
