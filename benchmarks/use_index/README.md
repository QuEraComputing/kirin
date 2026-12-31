# Def-use storage in kirin-ir

Repeatedly redirecting one known operand or graph yield used to search the
producer's entire list on every edit. This can make redirecting a high fan-out
value one use at a time quadratic. `replace_all_uses` already has a bulk path
and remains preferable when moving every use together.

## API and selection

Read `SSAInfo::uses()`, `BuilderSSAInfo::uses()` and `SSARef::uses()` as
`&[Use]`. Iteration, indexing, `len`, `is_empty`, `contains` and `to_vec` work
as before. The first two accessors used to expose a concrete `SmallVec`.
Remove any explicit `SmallVec` annotations and redundant `.as_slice()` calls.
Use `.to_vec()` to take an owned snapshot. All edits continue through
`Rewriter`.

The default keeps two uses inline and scans for single-site removal.
Enable the experimental alternative on the **kirin-ir dependency** with
`features = ["indexed-uses"]`. Cargo unifies features across normal dependents
of the same package version in a build, so opting in affects all those
consumers. This prototype selects the policy at build time across dialects
and stages. It adds no parameters to `Body`, `StageInfo` or `Rewriter`.

* A long list reuses its heap allocation via `SmallVec::into_vec`. After 16
  scans with at least 256 uses, the next such removal builds a slot-to-position
  hash map. The thresholds are experimental. The map takes linear time and
  space to build and enables expected constant-time known-slot removal.
  Single-site insertion and swap removal maintain the map. The next removal
  below the fan-out threshold returns to linear storage.
* The key includes the slot kind, its owning statement or graph, and its
  operand or yield index. Reading a value twice produces two entries.
  Malformed duplicate slots stay visible to `verify_derived`. A map unable
  to represent all slots falls back to scanning.
* Bulk changes discard positions and retain the same ordering rules as the
  default. Equality, debug output and serde use only the ordered sequence.
  Deserialization starts in linear storage. Verification compares the use
  multiset against the IR and also checks any installed positions.

## Reproduction

Run the following from the repository root on Linux, choosing an available CPU.

```sh
python3 benchmarks/use_index/compare.py --cpu 6 --pairs 30
```

For a single sample on other platforms, run each configuration directly.

```sh
cargo +1.98.0 bench --locked -p kirin-ir --bench use_index
cargo +1.98.0 bench --locked -p kirin-ir --bench use_index --features indexed-uses
```

Each case builds 16,384 single-operand readers grouped by fan-out. Each group
owns two block arguments. The timed pass redirects either one reader per
group or all of them in the same fixed shuffled order from the first
argument to the second. Both scenarios start from unedited IR. Time includes
`Rewriter` construction and drop, events, `replace_operand`, index setup and
maintenance. Building and cloning fixtures, checking source and destination
counts, `verify_derived` and dropping the stage happen outside the timer.
The test dialect's argument iterators allocate short vectors in both modes.

The driver discards three warm-up pairs, alternates run order and reports
median and p95 ns per edit and the median paired indexed/default ratio
with a seeded 95% bootstrap interval. At 4096 uses there are only four
groups, so the one-per-value timing is particularly noisy. These results
measure one editing operation. They do not establish a whole-pass speedup.

## Prototype results

Rust 1.98.0, x86-64 AMD EPYC 9R14, CPU 6, release builds, 30 pairs.
The table shows the run with less background compilation. In a separate
30-pair run during heavy compilation the all-reader ratios at 512, 1024 and
4096 uses were 0.88, 0.64 and 0.30. The first clear win occurred at the
same sampled fan-out in both runs.

| Fan-out | Move all, default ns p50 / p95 | Move all, indexed ns p50 / p95 | Paired ratio [95% CI] | One per value, default / indexed ns p50 |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 59.9 / 62.5 | 60.5 / 65.6 | 1.017 [1.001, 1.045] | 65.5 / 67.2 |
| 2 | 53.3 / 64.7 | 54.6 / 64.8 | 1.013 [0.989, 1.041] | 54.0 / 55.8 |
| 8 | 59.2 / 80.1 | 61.5 / 75.4 | 1.023 [0.997, 1.051] | 50.3 / 51.6 |
| 32 | 62.3 / 77.8 | 63.4 / 71.3 | 1.011 [1.001, 1.026] | 58.0 / 59.2 |
| 64 | 63.8 / 68.7 | 65.2 / 72.4 | 1.020 [1.011, 1.033] | 77.2 / 79.3 |
| 128 | 70.9 / 85.6 | 72.2 / 81.9 | 1.018 [1.007, 1.032] | 66.4 / 67.4 |
| 256 | 90.5 / 139.3 | 92.0 / 102.7 | 1.025 [1.001, 1.031] | 189.9 / 199.3 |
| 512 | 125.5 / 137.4 | 101.1 / 110.8 | 0.803 [0.798, 0.811] | 197.5 / 201.2 |
| 1024 | 187.5 / 199.6 | 100.5 / 123.3 | 0.537 [0.533, 0.544] | 586.2 / 650.6 |
| 4096 | 560.7 / 608.2 | 113.7 / 126.3 | 0.201 [0.200, 0.205] | 1676.2 / 1825.0 |

Both builds measured 24 bytes per `Use` and 120 bytes per
`SSAInfo<BuilderDialect>`. These sizes depend on the compiler and target.
Separate runs instrumented with `stats_alloc` 0.1.10 and `peak_alloc` 0.3.0
around the timed section at fan-out 4096 found eight extra allocations
(two per group) and a peak heap increase above the starting heap of
1,105,968 bytes versus 835,584 bytes when moving every reader. The groups
are edited serially, so the maps do not all coexist. One edit per value
made the same number of allocations in both builds. Keep the linear
default for sparse editing and ordinary small fan-out.
