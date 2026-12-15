# Operand-walk benchmark

Times warm, read-only walks over every statement of every function body in the
shared [benchmark language](../common/rust/language.rs). Each walk counts
operand edges and how many of those operands an `add` defines, so it exercises
the derived `HasArguments` iterators together with statement and SSA lookups.
Parsing and body discovery stay outside the timer.

## Run

From the Rust repository root:

```sh
cargo run --release --example operand_walk --features serde,parser,pretty -- \
  --families adds,mixed --sizes 4096 --walks typed,for,for_each
```

Each line of output is one JSON row with the counts and the median
microseconds per walk over `--groups` (default 5) groups of at least ~20 ms.
Every walk must agree on the counts before it is timed.

To compare revisions, build the driver at each one and time them in pairs:

```sh
python3 benchmarks/operand_walk/compare.py <base-rev> <rev>... \
  --rounds 8 --cpu 2 --output /absolute/path/to/rows.jsonl -- --sizes 4096
```

`compare.py` checks each revision out in a temporary worktree, overlays this
harness (and `benchmarks/common`) so revisions older than it can be measured,
and builds with `--locked`. Each round runs every build pinned to one CPU
(`taskset`), rotating the build order. It prints the median of the per-round
medians.

## Workloads

`size` is the number of payload operations in `@benchmark`; a one-add `@step`
callee is also walked.

| Family | Shape |
| --- | --- |
| `adds` | chain of `add`s, each reading the previous result and `%y` |
| `mixed` | rotating `add`, `sub`, `constant` and `call.named @step` |
| `mixed_cfg` | `mixed`, branching to a new block every 16 operations with two block arguments |
| `random` | `add`s reading earlier values sampled with replacement (fixed seed 715) |

## Walks

| Walk | Operand access |
| --- | --- |
| `typed` | reads `add` operands from the fields and uses a `for` loop over `arguments()` for any other statement |
| `for` | `for &arg in definition.arguments()` |
| `for_each` | `definition.arguments().for_each(...)` (driven by the iterator's `fold`) |

## Results

- [2026-12-15](results/2026-12-15/README.md): baseline vs. the operand-iterator
  changes, the rejected by-value-ID variant, and toy-lang size/build time.
