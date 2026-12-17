//! A language that composes the array dialects runs the shipped backward
//! analyses through their `StrongDemand` and `ClassicLiveness` rules.

use kirin::prelude::*;
use kirin_demand::{Demand, DemandAnalysis};
use kirin_interpreter::{Body, Callee, ProgramPoint};
use kirin_liveness::DenseLiveness;
use kirin_test_languages::ArrayLanguage;

type ArrayProgram = Program<StageInfo<ArrayLanguage>>;

/// `rank` and `len` are pure, so their dead results demand nothing. `replace`
/// writes through a reference, so it is a root even though it has no result.
const PROGRAM: &str = r#"
stage @test fn @main(array<4xi64>, array<?xi64>, array_ref<?xi64>, array<?xi64>, i64) -> i64;

specialize @test fn @main(array<4xi64>, array<?xi64>, array_ref<?xi64>, array<?xi64>, i64) -> i64 {
  ^entry(%a: array<4xi64>, %dead: array<?xi64>, %cell: array_ref<?xi64>, %new: array<?xi64>, %i: i64) {
    %rank = array.rank %dead -> i64;
    %len = array.len %dead -> i64;
    array.replace %cell, %new;
    %x = array.extract %a[%i] -> i64;
    ret %x;
  }
}
"#;

fn parse() -> (ArrayProgram, CompileStage, Callee) {
    let mut program = ArrayProgram::new();
    ParseProgramText::parse(&mut program, PROGRAM).expect("program parses");
    let stage = program.stage_by_name("test").expect("stage @test exists");
    let function = program
        .lookup_function_by_name("main")
        .expect("function @main exists");
    (program, stage, Callee::Function(function))
}

fn entry_block(program: &ArrayProgram, body: Body) -> (Block, Vec<SSAValue>) {
    let Body::CFG(cfg) = body else {
        panic!("@main has a CFG body")
    };
    let stage = program
        .stage(program.stage_by_name("test").unwrap())
        .unwrap();
    let block = cfg.blocks(stage).next().expect("entry block");
    let params = block
        .expect_info(stage)
        .arguments()
        .iter()
        .copied()
        .map(SSAValue::from)
        .collect();
    (block, params)
}

#[test]
fn strong_demand_follows_array_purity() {
    let (program, stage, callee) = parse();
    let result = DemandAnalysis::<StageInfo<ArrayLanguage>>::new(&program)
        .analyze(stage, callee, [Demand::Live])
        .expect("analysis succeeds");
    let root = result.root();
    let callable = result.callable_of(root).expect("root is reached");
    let (_, params) = entry_block(&program, callable.body(&program).unwrap());
    let live = |value: SSAValue| result.fact(root, value.into()) == Some(&Demand::Live);
    assert!(live(params[0]), "%a is read by the returned extract");
    assert!(!live(params[1]), "dead pure rank and len demand nothing");
    assert!(live(params[2]), "an impure replace demands its reference");
    assert!(live(params[3]), "an impure replace demands its contents");
    assert!(live(params[4]), "%i indexes the returned extract");
}

#[test]
fn classic_liveness_gens_every_array_operand() {
    let (program, stage, callee) = parse();
    let result = DenseLiveness::<StageInfo<ArrayLanguage>>::new(&program)
        .analyze(stage, callee)
        .expect("analysis succeeds");
    let root = result.root();
    let (block, params) = entry_block(&program, root.body(&program).unwrap());
    let live_in = result
        .fact(root, ProgramPoint::BlockEntry(block))
        .expect("entry is reached");
    for param in params {
        assert!(live_in.contains(param), "{param:?} is live on entry");
    }
}
