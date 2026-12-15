# kirin-layout

Add `kirin-layout` to a diagnostic tool or as a dev dependency. Normal Kirin
builds do not depend on it. No derive or language change is required.

```rust
let layout = kirin_layout::IrLayout::of::<MyLanguage>();
let report = kirin_layout::StageReport::measure(stage, |op| matches!(op, MyLanguage::Add { .. }));
println!("{:?} {:?}", layout.statement_slot, report.variants);
```

The classifier can be any closure returning an ordered key, such as an opcode
name or a dialect label. It runs once per live statement. Measuring a stage
scans statement and SSA slots and builds a count map. `Slots::measure` also
works on an individual arena. Slot counts include tombstones and spare
capacity. Nested buffers retained by deleted entries are outside the live
spill count. Reserved payload bytes exclude allocator rounding, strings,
other out-of-line fields and the report itself.

Run `cargo run --release -p kirin-layout --example layout` to compare
compiled enum shapes. Pass a GraphFunctionLanguage file containing stage
`@test` after `--` for live usage. The probe enum is a separate type.
Check the actual compiled language and slot sizes again after changing it.
Discriminants, padding and niches make the largest field an unreliable
predictor of savings. Boxing also adds a separate payload allocation per
nonzero boxed value and a pointer traversal.

On Rust 1.98.0 x86-64 the sample language is 80 bytes, aligned to 16.
Its 80-byte Call and 72-byte ControlFlow payloads illustrate why boxing
either alone leaves the probe at 80 bytes. Boxing both yields 64 bytes,
and boxing the signatures as well yields 48 bytes. Those sizes describe
the enum only. For example, 1,024 boxed calls and 255 boxed branches would
need 100,280 bytes of separate payload storage before allocator overhead.
