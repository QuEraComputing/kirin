# Operand cost — 16 December 2026

Rust 1.98.0 release, AMD EPYC 9R14, pinned to CPU 6 with
`taskset -c 6 python3 benchmarks/operand_cost/run.py 4096 32000`.
Measured source: the commit that adds this directory, on `rust` at
`a0f2ee974`. The host was shared (load average 2 to 8 on 32 cores), so
treat small ratios with care. Raw runner output is in
[`summary.csv`](summary.csv).

Each A/A row times a handwritten kernel against a copy that compiles to a
separate function at another address (the runner refuses to time copies
that were merged into one symbol). Graph walks and container reads get
separate noise bands: 1.9% (2.7% at 32,000) for graph walks, 18% (17%)
for container reads. A row is a difference only if its ratio is outside
its band and one side won all eight processes. Each band comes from one
kernel, so layout effects on other kernels can be larger; read rows near
the band as weak evidence.

## Generated / handwritten external iterator

Cost of the generated code shape, ratio at 4,096 (32,000) operations.
The generated path lost all eight processes in every row shown.

| Kernel | Chain | Random DAG | Mixed | Mixed CFG |
| --- | ---: | ---: | ---: | ---: |
| Inputs (for) | 2.10 (2.09) | 2.10 (2.11) | 1.62 (1.62) | 1.38 (1.32) |
| Inputs (for_each) | 3.64 (3.61) | 3.64 (3.62) | 2.60 (2.61) | 1.65 (1.48) |
| Definitions (for) | 1.43 (1.43) | 1.27 (1.25) | 1.19 (1.19) | 1.15 (1.13) |
| Definitions (for_each) | 1.43 (1.43) | 1.23 (1.23) | 1.36 (1.38) | 1.17 (1.15) |

Outputs and dispatch are noise in every case. Blocks are noise except
Mixed CFG, 1.062 (1.036), where the public statement iterator is slower.

## Handwritten external iterator / handwritten callback

Cost of external iteration, which a generated iterator cannot avoid.

| Kernel | Chain | Random DAG | Mixed | Mixed CFG |
| --- | ---: | ---: | ---: | ---: |
| Inputs | 1.63 (1.64) | 1.64 (1.64) | 1.60 (1.61) | 1.26 (1.17) |
| Definitions | 1.49 (1.50) | 1.32 (1.34) | 1.58 (1.57) | 1.26 (1.26) |

## Build and container

The add-only builder is noise: 1.001 at 4,096 and 0.998 at 32,000
operations, about 1.02 and 1.29 ms per chain.

The container kernel reads 4,096 bundles per call (1.7–11.3 µs). Its
loop is a few instructions, and placement alone moves it a lot: the A/A
copy, with identical instructions, is 20% slower than the original in
all eight processes. The derived `arguments()` over one `Vec` field is
slower than the slice iterator by 1.33× at length 1 and 1.23× at
length 16, just outside that band. Lengths 0 and 4 are noise. The
previous build of this benchmark, which lacked the separate A/A copy and
the one constant operation per call that keeps it separate, measured 1.32× at length 0, 1.12× at length 1 and 1.03× at length 16, so
these container ratios do not reproduce across builds. The runner labels
the container rows outside the band `inconclusive`, because the band is
wider than 10%; treat them as showing no stable difference.

## Allocations

`JEMALLOC` was unavailable on this host, so this run has no allocation
snapshot. The first revision of this benchmark (`316e65b`) measured equal
live bytes and allocation counts for both paths and no allocations during
walks; see the git history of this directory.
