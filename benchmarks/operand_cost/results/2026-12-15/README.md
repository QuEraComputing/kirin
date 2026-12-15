# Operand cost — 15 December 2026

Rust 1.98.0 release, AMD EPYC 9R14, pinned to CPU 6. Measured source:
the first revision of this benchmark (`316e65b`) on `rust` at `a0f2ee974`.

This revision had no handwritten external iterator. Its control for the
input and definition rows was the handwritten callback, so the gaps below
combine the generated iterator's cost with the cost of external iteration.
The current `_callback` rows separate the two. They have not been
measured on a quiet host yet.

Numbers are µs per full pass at 4,096 payload operations, generated /
callback control.

| Kernel | Chain | Random DAG | Mixed | Mixed CFG |
| --- | ---: | ---: | ---: | ---: |
| Inputs (for) | 41.58 / 10.95 | 41.51 / 10.82 | 31.24 / 11.54 | 35.67 / 19.40 |
| Inputs (for_each) | 40.52 / 10.93 | 40.36 / 10.81 | 30.87 / 11.54 | 34.78 / 19.41 |
| Outputs | 10.50 / 10.74 | 10.39 / 10.53 | 11.01 / 10.79 | 17.95 / 17.98 |
| Dispatch | 10.23 / 10.25 | 10.11 / 10.10 | 10.17 / 10.19 | 17.08 / 17.11 |
| Blocks | 10.28 / 10.09 | 10.08 / 9.97 | 10.02 / 9.99 | 12.84 / 12.13 |
| Definitions (for) | 53.76 / 22.53 | 63.58 / 37.54 | 41.55 / 20.23 | 53.23 / 36.33 |
| Definitions (for_each) | 47.98 / 22.63 | 60.94 / 37.57 | 38.34 / 20.32 | 49.80 / 36.12 |

The input and definition rows exceed the noise threshold, and the generated
path lost all eight processes on each input at 4,096 and 32,000
operations. At 32,000 operations the input `for` ratios were 3.85×, 3.85×,
2.78× and 1.62× in column order. Outputs and dispatch are within 5%;
blocks are within 5% except Mixed CFG (5.8%), whose win count was not
recorded. The build and container kernels of this revision are not reported:
build timed finalization and destruction with the add path, and the
container samples ran below the 500 µs target.

Allocations at 4,096 operations matched for both paths:

| Case | Live bytes | Setup allocations | Extra walk allocations |
| --- | ---: | ---: | ---: |
| Chain | 2,721,088 | 104 | 0 |
| DAG | 2,815,264 | 1,972 | 0 |
| Mixed | 2,737,472 | 1,128 | 0 |
| CFG | 2,830,640 | 7,247 | 0 |
