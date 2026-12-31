//! cargo run -p kirin-layout --release --example layout -- [input.kirin]
mod probe;

use kirin::prelude::*;
use kirin_layout::{IrLayout, StageReport};
use kirin_test_languages::GraphFunctionLanguage as Language;
use probe::{Calls, Cf, Probe, Sig};
use std::alloc::Layout;

/// Statements whose payload a probe may box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Payload {
    Call,
    Cf,
    Signature,
    Inline,
}

fn main() {
    let ir = IrLayout::of::<Language>();
    let inline = &Probe::ALL[0];
    assert_eq!(
        inline.language, ir.language,
        "probe drifted from the language"
    );
    assert_eq!(
        inline.statement_slot, ir.statement_slot,
        "slot mirror drifted"
    );
    println!("type,size,align");
    for (name, layout) in [
        ("language", ir.language),
        ("statement slot", ir.statement_slot),
        ("SSA slot", ir.ssa_slot),
        ("block slot", ir.block_slot),
        ("use", ir.use_edge),
        ("Call", Layout::new::<Calls>()),
        ("ControlFlow", Layout::new::<Cf>()),
        ("Signature", Layout::new::<Sig>()),
    ] {
        println!("{name},{},{}", layout.size(), layout.align());
    }
    println!("\nprobe,enum size,statement slot size");
    for probe in &Probe::ALL {
        let (name, language, slot) = (probe.name, probe.language, probe.statement_slot);
        println!("{name},{},{}", language.size(), slot.size());
    }

    let Some(path) = std::env::args_os().nth(1) else {
        return;
    };
    let mut program = Program::<StageInfo<Language>>::new();
    program
        .parse(&std::fs::read_to_string(path).unwrap())
        .unwrap();
    for stage in program.stages() {
        verify_derived(stage).unwrap();
        let report = StageReport::measure(stage);
        println!("\n{report:#?}");
        println!("reserved bytes = {}", report.reserved_bytes());
        println!(
            "{:#?}",
            StageReport::variants(stage, StageReport::variant_name)
        );

        let payloads = StageReport::variants(stage, |op| match op {
            Language::Call(_) => Payload::Call,
            Language::Cf(_) => Payload::Cf,
            Language::Function { .. }
            | Language::GraphFunction { .. }
            | Language::LinearFunction { .. }
            | Language::UnGraphFunction { .. }
            | Language::Declaration { .. } => Payload::Signature,
            Language::GraphEval { .. }
            | Language::Arith(_)
            | Language::Constant(_)
            | Language::Return(_) => Payload::Inline,
        });
        let count = |payload| payloads.get(&payload).copied().unwrap_or(0);
        let slots = report.statements;
        let reserved = slots.live + slots.deleted + slots.spare;
        println!("\nprobe,slot bytes saved,boxed payload bytes,net bytes saved");
        for probe in &Probe::ALL {
            let saved = (inline.statement_slot.size() - probe.statement_slot.size()) * reserved;
            let boxed = probe.boxed;
            let payload = [
                (boxed.call, count(Payload::Call) * size_of::<Calls>()),
                (boxed.cf, count(Payload::Cf) * size_of::<Cf>()),
                (boxed.sig, count(Payload::Signature) * size_of::<Sig>()),
            ]
            .into_iter()
            .filter_map(|(on, bytes)| on.then_some(bytes))
            .sum::<usize>();
            let net = saved as isize - payload as isize;
            println!("{},{saved},{payload},{net}", probe.name);
        }
    }
}
