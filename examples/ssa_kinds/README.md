# Repeated SSA definition lookups

`StageInfo::ssa_kind_index()` builds a dense table of `Option<SSAKind>` for a read-only analysis. It allocates one slot per arena position, including holes. The stage keeps its canonical SSA records. This preserves borrowed `SSAInfo` references, growable reverse uses, public arena access, and the serialized representation.

```rust
let kinds = stage.ssa_kind_index();
for &value in operands {
    if let Some(SSAKind::Result(owner, position)) = kinds.get(value) {
        visit(owner.definition(kinds.stage()), *position);
    }
}
```

Reuse one index while the stage is unchanged. The borrow prevents using that index across a rewrite or ID remapping. Build a fresh one after editing. Ordinary `get_info` remains the default and avoids extra memory. For a pass that also reads types or uses, it can be cheaper to take the whole record once.

## Run

From the workspace root on Linux, with Python 3 and a CPU available for pinning, run

```sh
cargo +1.98.0 build --locked --release --example ssa_kinds
# Optional, for heap snapshots in separate processes
export JEMALLOC=/usr/lib/x86_64-linux-gnu/libjemalloc.so.2
taskset -c 18 python3 examples/ssa_kinds/run.py
```

Choose an available CPU or omit `taskset -c 18`. Unset `JEMALLOC` to skip heap snapshots. Generated fixtures and timing samples go under `target/ssa-kinds`. Each timing sample records repetitions and total nanoseconds. The `counts` and `storage` records give edges and matching add producers, and SSA slots and index payload bytes respectively.

A single release binary compares `value.get_info(stage).map(SSAInfo::kind)` with `kinds.get(value)` on the same parsed and verified `GraphFunctionLanguage` stage. Both paths validate each lookup. The typed walk reads add operands directly, with a generic fallback on every other statement. The generic walk always iterates operands. Both traverse all functions, including terminators, and count operands whose defining statement is an add. The probe checks every indexed kind against the stage, checks counts across kernels and validates expected edge counts. Construction measures a fresh allocation, collection and drop. The timed walks reuse an index. Parsing and verification run outside the timers.

## Measurements

Median wall µs across eight processes per input, seven warmed groups per process, rotating query order. Rust 1.98.0 release on a shared AMD EPYC 9R14, CPU 18. Each arrow compares the existing stage lookup with the optional index. Construction is listed separately. Timings vary on the shared host, particularly on larger inputs.

| Payload | Ops | Build + drop | Typed walk | Generic walk |
|---|---:|---:|---:|---:|
| Add chains | 4,096 | 5.65 | 20.64 → 15.92 | 82.98 → 84.32 |
| Random adds | 4,096 | 5.84 | 36.34 → 25.40 | 127.95 → 110.79 |
| Mixed | 4,096 | 4.14 | 72.18 → 63.58 | 95.24 → 88.10 |
| Mixed CFG | 4,096 | 4.67 | 83.02 → 73.17 | 105.60 → 95.90 |
| Add chains | 32,000 | 49.46 | 158.07 → 124.38 | 648.00 → 658.49 |
| Random adds | 32,000 | 49.15 | 427.65 → 307.47 | 1,590.40 → 1,369.46 |
| Mixed | 32,000 | 49.58 | 646.12 → 621.63 | 779.17 → 751.92 |
| Mixed CFG | 32,000 | 55.99 | 722.35 → 690.61 | 846.12 → 814.52 |
| Add chains | 100,000 | 186.19 | 689.88 → 418.15 | 2,039.01 → 2,062.21 |
| Random adds | 100,000 | 240.58 | 2,501.15 → 1,316.07 | 9,400.46 → 5,649.99 |
| Mixed | 100,000 | 483.13 | 3,527.29 → 2,236.42 | 3,604.20 → 2,843.76 |
| Mixed CFG | 100,000 | 234.61 | 3,878.21 → 2,977.35 | 3,910.96 → 3,296.86 |

Random dependencies sample earlier values uniformly with replacement in a CFG block (seed 715). On the largest random input, both indexed walks won all eight pairs even when adding the separately measured construction time. The generic chain walk was slightly slower across all sizes. At 32,000 mixed operations the index cost exceeded the savings of a single walk. Mixed runs contain equal counts of constants, calls, adds and subtracts, with two forwarded operands every 16 operations in the CFG case.

### Heap cost

Separate processes use jemalloc exit snapshots with one arena and thread caching disabled. Values below are retained allocated bytes after subtracting the empty process, including the parsed program. They exclude peak construction costs. Each row uses 100,000 operations.

| Payload | Stage | Stage + index | Extra bytes |
|---|---:|---:|---:|
| Add chains | 50,070,944 | 52,692,384 | 2,621,440 |
| Random adds | 50,298,048 | 52,919,488 | 2,621,440 |
| Mixed | 48,363,240 | 50,984,680 | 2,621,440 |
| Mixed CFG | 60,786,568 | 63,932,296 | 3,145,728 |

The 100,002 random SSA slots used a 2,400,048-byte index payload (24 bytes per slot). Allocator rounding made the measured increment larger. This is an extra allocation users choose for locality, with no space cost for passes that omit the index.
