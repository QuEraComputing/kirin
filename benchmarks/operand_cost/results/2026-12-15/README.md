# Operand cost — 15 December 2026

Rust 1.98.0 release, AMD EPYC 9R14, pinned to CPU 6 with
`taskset -c 6 python3 benchmarks/operand_cost/run.py 4096 32000`.
Measured source: `a223401ba`, on `rust` at `a0f2ee974`. The host was
shared (load average about 6 on 32 cores), so treat small ratios with
care. Raw runner output is in [`summary.csv`](summary.csv).

The A/A rows (a handwritten kernel timed against an identical copy) put
the noise band at 1.8% at both sizes. A row is a difference only if its
ratio is outside that band and one side won all eight processes. The band
comes from one kernel, so layout effects on other kernels can be larger;
read rows near the band as weak evidence.

## Generated / handwritten external iterator

Cost of the generated code shape, ratio at 4,096 (32,000) operations.
The generated path lost all eight processes in every row shown.

| Kernel | Chain | Random DAG | Mixed | Mixed CFG |
| --- | ---: | ---: | ---: | ---: |
| Inputs (for) | 2.10 (2.10) | 2.10 (2.11) | 1.59 (1.60) | 1.36 (1.30) |
| Inputs (for_each) | 3.31 (3.30) | 3.29 (3.30) | 2.45 (2.50) | 1.58 (1.45) |
| Definitions (for) | 1.45 (1.44) | 1.28 (1.26) | 1.20 (1.20) | 1.15 (1.13) |
| Definitions (for_each) | 1.43 (1.43) | 1.23 (1.23) | 1.36 (1.38) | 1.16 (1.15) |

Outputs and dispatch are noise in every case. Blocks are noise except
Mixed CFG, 1.067 (1.044), where the public statement iterator is slower.

## Handwritten external iterator / handwritten callback

Cost of external iteration, which a generated iterator cannot avoid.

| Kernel | Chain | Random DAG | Mixed | Mixed CFG |
| --- | ---: | ---: | ---: | ---: |
| Inputs | 1.62 (1.63) | 1.62 (1.63) | 1.59 (1.63) | 1.29 (1.21) |
| Definitions | 1.44 (1.45) | 1.31 (1.32) | 1.54 (1.59) | 1.26 (1.26) |

## Build and container

The add-only builder is noise: 1.003 at 4,096 and 0.996 at 32,000
operations, about 1.03 and 1.24 ms per chain.

The container kernel reads 4,096 bundles per call (1.7–9.6 µs). The derived
`arguments()` over one `Vec` field is slower than the slice iterator by
1.32× at length 0 (about 0.13 ns per bundle), 1.12× at length 1 and 1.03×
at length 16 (1.04× at 32,000). Length 4 is noise.

## Allocations

`JEMALLOC` was unavailable on this host, so this run has no allocation
snapshot. The first revision of this benchmark (`316e65b`) measured equal
live bytes and allocation counts for both paths and no allocations during
walks; see the git history of this file.
