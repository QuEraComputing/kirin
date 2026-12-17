# Text parsing benchmark

Times fresh program construction, parsing and IR emission of generated
Kirin text. Nothing else is timed: dropping the program is outside the timer.

## Run

From the repository root:

```sh
cargo run --release --example parse --features serde -- <family> <size> [repeats] [warmups]
```

Each run prints one JSON line with the statement count, the median and the
individual samples. Defaults are 30 repeats and 5 warmups.

| Family | Language | Input |
| --- | --- | --- |
| `chain`, `diamond`, `nested_cfg`, `loop`, `calls`, `calls_same`, `recursion` | `BenchmarkLanguage` (`../common/rust/language.rs`) | the shared workloads of [`workloads.json`](../common/workloads.json); `size` must be a multiple of 4 |
| `functions` | `BenchmarkLanguage` | `size` declarations of four operations each |
| `leading` | `LeadingLanguage` (`rust/main.rs`), shaped like toy-lang's `HighLevel` | the input of `functions` |
| `namespaced` | `kirin_test_languages::NamespacedLanguage` | a chain of `size` `arith.*` operations |
| `scf` | `kirin_test_languages::ScfFunctionLanguage` | a chain of `size / 2` `if` statements, one operation per arm |

`calls`, `calls_same` and `recursion` are call-heavy: `call.named` is a
wrapped dialect with a typed variadic result list, parsed through
`try_map`. In Chumsky 0.10 a `try_map` whose parser fails drops the errors
recorded before it, even when the head rules the statement out, so the
router must still try such a dialect in declaration order. `leading` puts
one first, as toy-lang does: `Lexical` runs before every statement.

To compare two revisions, run the same family and size on each and compare
the medians; repeat a run when the spread of its samples is large.
