//! The layout example's probes must keep describing the real language.
#[path = "../examples/layout/probe.rs"]
mod probe;

use kirin_layout::IrLayout;
use kirin_test_languages::GraphFunctionLanguage as Language;
use probe::Probe;

#[test]
fn inline_probe_matches_the_language_and_its_slot() {
    let ir = IrLayout::of::<Language>();
    let inline = &Probe::ALL[0];
    assert_eq!(inline.language, ir.language);
    assert_eq!(inline.statement_slot, ir.statement_slot);
}

#[test]
fn boxing_probes_never_grow_the_slot() {
    let [inline, boxed @ ..] = &Probe::ALL;
    assert_eq!(inline.name, "inline");
    for probe in boxed {
        let b = probe.boxed;
        assert!(b.call || b.cf || b.sig, "{} boxes nothing", probe.name);
        assert!(probe.statement_slot.size() <= inline.statement_slot.size());
    }
}
