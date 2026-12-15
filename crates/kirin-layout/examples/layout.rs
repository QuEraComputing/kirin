//! cargo run -p kirin-layout --release --example layout -- [input.kirin]
use kirin::prelude::*;
use kirin_arith::{Arith, ArithType, ArithValue};
use kirin_cf::ControlFlow;
use kirin_constant::Constant;
use kirin_function::{Call, Return};
use kirin_layout::{IrLayout, StageReport};
use kirin_test_languages::GraphFunctionLanguage as Language;
use std::alloc::Layout;

type Cf = ControlFlow<ArithType>;
type Calls = Call<ArithType>;
type Sig = Signature<ArithType>;

// Compiled layout probes only. Keep the variants of GraphFunctionLanguage,
// including the large function signatures that bound the savings from boxing.
#[allow(dead_code)]
enum Shape<C, F, S> {
    Function(CFG, S),
    Graph(DiGraph, S),
    Linear(Block, S),
    Undirected(UnGraph, S),
    Declaration(S),
    Eval(SSAValue, SSAValue, DiGraph, ResultValue),
    Arithmetic(Arith<ArithType>),
    Branch(F),
    Literal(Constant<ArithValue, ArithType>),
    Call(C),
    Return(Return<ArithType>),
}

fn main() {
    let ir = IrLayout::of::<Language>();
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
        ("probe inline", Layout::new::<Shape<Calls, Cf, Sig>>()),
        (
            "probe boxed Call",
            Layout::new::<Shape<Box<Calls>, Cf, Sig>>(),
        ),
        (
            "probe boxed Cf",
            Layout::new::<Shape<Calls, Box<Cf>, Sig>>(),
        ),
        (
            "probe both",
            Layout::new::<Shape<Box<Calls>, Box<Cf>, Sig>>(),
        ),
        (
            "probe both and signatures",
            Layout::new::<Shape<Box<Calls>, Box<Cf>, Box<Sig>>>(),
        ),
    ] {
        println!("{name},{},{}", layout.size(), layout.align());
    }

    let Some(path) = std::env::args_os().nth(1) else {
        return;
    };
    let mut program = Program::<StageInfo<Language>>::new();
    program
        .parse(&std::fs::read_to_string(path).unwrap())
        .unwrap();
    let stage = program
        .stage(program.stage_by_name("test").unwrap())
        .unwrap();
    verify_derived(stage).unwrap();
    let classify = |op: &Language| match op {
        Language::Arith(_) => "arith",
        Language::Cf(_) => "control flow",
        Language::Call(_) => "call",
        Language::Constant(_) => "constant",
        Language::Return(_) => "return",
        _ => "other",
    };
    let report = StageReport::measure(stage, classify);
    println!("{report:#?}");
    println!(
        "statement slot bytes = {}, SSA slot bytes = {}",
        report.statements.reserved_bytes(),
        report.ssa.reserved_bytes()
    );
}
