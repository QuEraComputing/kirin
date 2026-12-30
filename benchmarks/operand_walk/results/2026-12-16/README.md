# Operand-walk measurements — 16 December 2026

Re-run of the [15 December](../2026-12-15/README.md) comparison with two
changes: the pinned CI toolchain (Rust 1.98.0 instead of 1.100.1), and a
harness in which each walk kernel is its own `#[inline(never)]` function,
selected once per timed walk instead of by a string match per statement.

Revisions: baseline `a0f2ee974` (`rust` before the operand-iterator work),
`488f8bf5b` (iterator inlining and `fold` for immutable `arguments()`, by-value
Statement/SSA diagnostics), and `82a76a06e` (the same, with `fold`, `size_hint`
and `#[inline]` forwarded for every derived field iterator).

Host: AMD EPYC 9R14, 32 logical CPUs, shared with other builds. Rust: rustc
1.98.0, release build. Command:

```sh
RUSTUP_TOOLCHAIN=1.98.0 python3 benchmarks/operand_walk/compare.py \
  a0f2ee974 488f8bf5b 82a76a06e --rounds 8 --cpu 7 --output rows.jsonl -- \
  --sizes 256,4096,32000
```

Every build ran pinned to CPU 7, eight rounds with rotating build order. Each
cell is the median of eight per-round medians of five ≥20 ms groups. All rows
are in [rows.jsonl](rows.jsonl).

### Typed walk, size 4,096 (µs per walk)

| Workload | Baseline `a0f2ee974` | `488f8bf5b` | `82a76a06e` |
| --- | ---: | ---: | ---: |
| Addition chain | 26.2 | 18.4 | 18.4 |
| Mixed dialects | 38.5 | 24.3 | 24.3 |
| Mixed with CFG branches | 47.2 | 32.0 | 31.9 |
| Random SSA dependencies | 44.6 | 34.1 | 33.9 |

### Generic `for` walk, size 4,096 (µs per walk)

| Workload | Baseline `a0f2ee974` | `488f8bf5b` | `82a76a06e` |
| --- | ---: | ---: | ---: |
| Addition chain | 56.0 | 37.8 | 43.0 |
| Mixed dialects | 45.1 | 29.0 | 30.8 |
| Mixed with CFG branches | 56.3 | 36.1 | 35.6 |
| Random SSA dependencies | 71.9 | 51.1 | 50.2 |

### Generic `for_each` walk, size 4,096 (µs per walk)

| Workload | Baseline `a0f2ee974` | `488f8bf5b` | `82a76a06e` |
| --- | ---: | ---: | ---: |
| Addition chain | 56.5 | 22.6 | 22.7 |
| Mixed dialects | 45.0 | 23.4 | 22.7 |
| Mixed with CFG branches | 56.0 | 28.5 | 27.7 |
| Random SSA dependencies | 71.2 | 37.7 | 37.3 |

## Summary over all 36 workload/size/walk cells

- `82a76a06e` beat the baseline in 288/288 paired rounds; median per-round
  ratio 0.643, per-cell medians 0.403 to 0.830. `488f8bf5b` beat it in
  269/288 (median 0.645).
- `82a76a06e` against `488f8bf5b`: neutral on typed (40/96 wins, median ratio
  1.002) and `for_each` (69/96, 0.991), but slower on the generic `for` walk
  over the addition chain (1.06-1.10 per cell) and mixed dialects (1.049 at
  every size); 24/96 wins, median 1.032. The CFG and random workloads are
  neutral.

## Walk-kernel code size

`nm -S` symbol sizes in the same 1.98.0 release builds of the driver:

| Revision | `walk_typed` | `walk_for` | `walk_for_each` | driver `.text` |
| --- | ---: | ---: | ---: | ---: |
| `a0f2ee974` | 1,567 | 1,258 | 1,258 | 1,530,771 |
| `488f8bf5b` | 3,526 | 3,115 | 3,339 | 1,540,755 |
| `82a76a06e` | 3,526 | 3,115 | 3,339 | 1,542,051 |

The baseline's `for` and `for_each` kernels call `arguments()` and `next()`
out of line; the inlined iterators roughly double or triple each kernel's
size. Extending `fold`/`size_hint`/`#[inline]` to the other field iterators
leaves the operand-walk kernels unchanged.
