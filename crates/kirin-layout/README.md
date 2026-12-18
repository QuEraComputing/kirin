# kirin-layout

Add `kirin-layout` to a diagnostic tool or as a dev dependency. Normal Kirin
builds do not depend on it. No derive or language change is required.

```rust
let layout = kirin_layout::IrLayout::of::<MyLanguage>();
let report = kirin_layout::StageReport::measure(stage);
let variants = kirin_layout::StageReport::variants(stage, kirin_layout::StageReport::variant_name);
println!("{:?} {} {variants:?}", layout.statement_slot, report.reserved_bytes());
```

`StageReport::measure` accepts a finalized `StageInfo` or a `BuilderStageInfo`;
measure each stage of a multi-stage program separately. It reports the slots
of every arena the stage owns (statements, SSA values, blocks, CFGs, digraphs,
ungraphs, staged functions, modules) and the storage kirin-ir reports
(`ListStorage`) for SSA use lists and block predecessor lists. `Slots::measure` also
works on an individual arena. A builder stage keeps the SSA values it
creates in a separate layer arena, reported as `SsaStorage::layer`. Slot counts include tombstones and spare
capacity. Nested buffers retained by deleted entries are outside the live
list storage. Reserved bytes exclude allocator rounding, the symbol intern
table, strings, other out-of-line fields and the report itself.

`StageReport::variants` counts live statements by any closure returning an
ordered key, such as an opcode or a dialect label; it runs once per live
statement. `StageReport::variant_name` reads the key from `Debug` output and
follows wrapped variants (`Arith(Add { .. })` becomes `Arith::Add`). It
stops at a payload named like its variant (`Return(Return { .. })` is
`Return`), at `Some`/`None` and at IR identifiers (`Ret(SSAValue(3))` is
`Ret`). It is a `Debug` heuristic; pass a hand-written key when a payload
struct would be misread as a variant.

Run `cargo run --release -p kirin-layout --example layout` to compare
compiled enum shapes and the statement slots they produce. Pass a
GraphFunctionLanguage file after `--` to report every stage and the net
effect of each probe on it. The probe enum and its statement-slot mirror are
separate types; `tests/probe.rs` fails if either stops matching the real
language. Discriminants, padding and niches make the largest field an
unreliable predictor of savings. Boxing also adds a separate payload
allocation per nonzero boxed value and a pointer traversal.

On Rust 1.98.0 x86-64 the sample language is 80 bytes, aligned to 16, and
its statement slot is 160 bytes. Memory is reserved per slot, so the slot
column is what boxing saves:

| probe | enum bytes | statement slot bytes |
|-------|-----------:|---------------------:|
| inline | 80 | 160 |
| box Call (80-byte payload) | 80 | 160 |
| box ControlFlow (72-byte payload) | 80 | 160 |
| box both | 64 | 144 |
| box both and the 48-byte signatures | 48 | 128 |

Net bytes saved = slot bytes saved per slot x reserved statement slots
(live, deleted and spare) - boxed payload bytes of live statements. For
example, 1,024 boxed calls and 255 boxed branches need 100,280 bytes of
separate payload before allocator overhead; boxing both saves 16 bytes per
slot, so it only pays for itself above 6,268 reserved statement slots, and
less often still once allocator overhead is counted.
