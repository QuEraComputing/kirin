# Repeated SSA definition lookups

`StageInfo::ssa_kind_index()` exists only with the kirin-ir `unstable-ssa-kind-index` feature and is hidden from the docs: no in-tree pass uses it yet, and it may be replaced by an owned table that an analysis database can cache and invalidate. It builds a dense table of SSA kinds for a read-only analysis. It allocates one packed 8-byte slot per arena position, including holes: a `u32` owner ID and a `u32` holding a 3-bit tag and the result, argument or port position. A kind whose owner ID or position does not fit is marked wide and read back from the stage. `get` returns `Option<SSAKind>` by value. The stage keeps its canonical SSA records. This preserves borrowed `SSAInfo` references, growable reverse uses, public arena access, and the serialized representation.

```rust
let kinds = stage.ssa_kind_index();
for &value in operands {
    if let Some(SSAKind::Result(owner, position)) = kinds.get(value) {
        visit(owner.definition(kinds.stage()), position);
    }
}
```

Reuse one index while the stage is unchanged. The borrow prevents using that index across a rewrite or ID remapping. Build a fresh one after editing. Ordinary `get_info` remains the default and avoids extra memory. For a pass that also reads types or uses, it can be cheaper to take the whole record once.

## Run

From the workspace root, with Python 3, run

```sh
cargo +1.98.0 build --locked --release --example ssa_kinds
python3 benchmarks/ssa_kinds/run.py
```

The example requires the `parser` feature (on by default); the workspace root enables `unstable-ssa-kind-index` through its kirin-ir dev-dependency. Pinning the runner to one idle CPU (for example with `taskset` on Linux) reduces noise. To also take heap snapshots in separate processes, set `JEMALLOC` to the path of a `libjemalloc` shared library, which is preloaded on Linux. The runner reads `CARGO_TARGET_DIR` (default `target`) for the binary, and writes generated fixtures and timing samples under `<target>/ssa-kinds`. Each timing sample records repetitions and total nanoseconds. The `counts` record gives edges and matching add producers.

A single release binary compares `value.get_info(stage).map(SSAInfo::kind)` with `kinds.get(value)` on the same parsed and verified `GraphFunctionLanguage` stage. Both paths validate each lookup. The typed walk reads add operands directly, with a generic fallback on every other statement. The generic walk always iterates operands. Both traverse all functions, including terminators, and count operands whose defining statement is an add. The probe checks every indexed kind against the stage, checks counts across kernels and validates expected edge counts. Construction measures a fresh allocation, collection and drop. The timed walks reuse an index. Parsing and verification run outside the timers.

## Measurements

Median wall µs across eight processes per input, seven warmed groups per process, rotating query order, measured with the packed 8-byte layout. Rust 1.98.0 release on a shared AMD EPYC 9R14, pinned to CPU 30 (load average about 4 of 32 cores). A second run on CPU 29 agreed within a few percent on every row except the 100,000-operation CFG walks (about 10%). Each arrow compares the existing stage lookup with the optional index. Construction is listed separately.

| Payload | Ops | Build + drop | Typed walk | Generic walk |
|---|---:|---:|---:|---:|
| Add chains | 4,096 | 7.52 | 20.99 → 16.14 | 83.54 → 80.54 |
| Random adds | 4,096 | 7.59 | 35.13 → 25.88 | 126.94 → 102.55 |
| Mixed | 4,096 | 7.58 | 69.91 → 63.47 | 94.81 → 87.99 |
| Mixed CFG | 4,096 | 8.60 | 79.61 → 70.83 | 103.53 → 94.81 |
| Add chains | 32,000 | 58.23 | 164.27 → 124.04 | 658.91 → 630.88 |
| Random adds | 32,000 | 58.12 | 414.91 → 306.56 | 1,516.21 → 1,204.85 |
| Mixed | 32,000 | 79.94 | 685.22 → 631.57 | 812.53 → 751.38 |
| Mixed CFG | 32,000 | 66.86 | 728.06 → 698.59 | 848.67 → 809.66 |
| Add chains | 100,000 | 597.90 | 854.12 → 405.23 | 3,133.87 → 1,971.67 |
| Random adds | 100,000 | 189.85 | 2,504.37 → 1,308.68 | 8,220.90 → 4,905.76 |
| Mixed | 100,000 | 285.87 | 3,555.07 → 2,178.26 | 3,763.49 → 2,550.25 |
| Mixed CFG | 100,000 | 222.09 | 3,160.98 → 2,564.47 | 3,512.74 → 2,883.46 |

Random dependencies sample earlier values uniformly with replacement in a CFG block (seed 715). Mixed runs contain equal counts of constants, calls, adds and subtracts, with two forwarded operands every 16 operations in the CFG case. Every indexed walk was faster than the stage lookup. Construction is not free: at 32,000 mixed operations it costs 79.94 µs against 53.7 µs saved per typed walk and 61.2 µs per generic walk, so break-even is about two walks per stage edit. At 100,000 operations the build time depends on where glibc malloc places the 800 KB table, not on the payload. Repeated single-process reruns (CPU 30) gave three stable levels, about 188, 285 and 590 µs. With default settings the add chain built in 188 µs and random adds in 285 µs; setting only `MALLOC_TRIM_THRESHOLD_` moved them to 590 µs and 187 µs. On the slow level the table is mmapped and returned to the OS on drop. Each build then takes about 200 more minor page faults (the table's 196 pages) and one more `munmap`, according to `/usr/bin/time` and `strace -c`. So the table fill itself costs about 190 µs at 100,000 slots. A client that builds the index once per edit should budget for the slow level, at which one typed walk on the add chain does not repay the build. No shipped analysis uses the index yet, so these are synthetic walks, and no real client has been shown to reach two walks per edit.

### Heap cost

Separate processes use jemalloc exit snapshots with one arena and thread caching disabled. Values below are retained allocated bytes after subtracting the empty process, including the parsed program. They exclude peak construction costs. Each row uses 100,000 operations.

| Payload | Stage | Stage + index | Extra bytes |
|---|---:|---:|---:|
| Add chains | 50,070,928 | 50,988,432 | 917,504 |
| Random adds | 50,298,032 | 51,215,536 | 917,504 |
| Mixed | 48,363,224 | 49,280,728 | 917,504 |
| Mixed CFG | 60,786,552 | 61,704,056 | 917,504 |

The 100,002 random SSA slots need an 800,016-byte index payload (8 bytes per slot); allocator rounding makes the measured increment 917,504 bytes, under 2% of the stage. This is an extra allocation users choose for locality, with no space cost for passes that omit the index.
