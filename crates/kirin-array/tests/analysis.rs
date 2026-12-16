//! A language that composes `Array` runs the shipped backward analyses
//! through the dialect's `StrongDemand` and `ClassicLiveness` rules.

use kirin::prelude::*;
use kirin_array::Array;
use kirin_demand::{Demand, DemandAnalysis};
use kirin_function::Return;
use kirin_interpreter::dialect::{
    ClassicLiveness, ClassicLivenessInterp, DemandInterp, DenseBackwardEffect, Interpretable,
    SparseBackwardEffect, StrongDemand,
};
use kirin_interpreter::{Body, Callee, ProgramPoint};
use kirin_liveness::DenseLiveness;
use kirin_test_types::RankedType;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = RankedType)]
enum ArrayFunctionLanguage {
    #[chumsky(format = "fn {:name}{sig} {body:callable}")]
    Function {
        #[kirin(callable_body)]
        body: CFG,
        sig: Signature<RankedType>,
    },
    #[wraps]
    Array(Array<RankedType>),
    #[wraps]
    Return(Return<RankedType>),
}

impl<I> Interpretable<I, StrongDemand> for ArrayFunctionLanguage
where
    I: DemandInterp,
    I::Value: HasBottom + PartialEq,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        match self {
            Self::Function { .. } => Ok(SparseBackwardEffect::Next),
            Self::Array(op) => op.interpret(interp),
            Self::Return(op) => op.interpret(interp),
        }
    }
}

impl<I> Interpretable<I, ClassicLiveness> for ArrayFunctionLanguage
where
    I: ClassicLivenessInterp,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        match self {
            Self::Function { .. } => Ok(DenseBackwardEffect::Next),
            Self::Array(op) => op.interpret(interp),
            Self::Return(op) => op.interpret(interp),
        }
    }
}

/// `rank` is pure, so its dead result demands nothing. `len` checks its
/// operand at runtime, so it stays a root even though its result is unused.
const PROGRAM: &str = r#"
stage @test fn @main(array<4xi64>, array<?xi64>, array<?xi64>, i64) -> i64;

specialize @test fn @main(array<4xi64>, array<?xi64>, array<?xi64>, i64) -> i64 cfg {
  ^entry(%a: array<4xi64>, %pure: array<?xi64>, %checked: array<?xi64>, %i: i64) {
    %rank = rank %pure -> i64;
    %len = len %checked -> i64;
    %x = extract %a[%i] -> i64;
    ret %x;
  }
}
"#;

type Program = kirin::prelude::Program<StageInfo<ArrayFunctionLanguage>>;

fn parse() -> (Program, CompileStage, Callee) {
    let mut program = Program::new();
    ParseProgramText::parse(&mut program, PROGRAM).expect("program parses");
    let stage = program.stage_by_name("test").expect("stage @test exists");
    let function = program
        .lookup_function_by_name("main")
        .expect("function @main exists");
    (program, stage, Callee::Function(function))
}

fn entry_block(program: &Program, body: Body) -> (Block, Vec<SSAValue>) {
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
    let result = DemandAnalysis::<_>::new(&program)
        .analyze(stage, callee, [Demand::Live])
        .expect("analysis succeeds");
    let root = result.root();
    let callable = result.callable_of(root).expect("root is reached");
    let (_, params) = entry_block(&program, callable.body(&program).unwrap());
    let live = |value: SSAValue| result.fact(root, value.into()) == Some(&Demand::Live);
    assert!(live(params[0]), "%a is read by the returned extract");
    assert!(!live(params[1]), "a dead pure rank demands nothing");
    assert!(live(params[2]), "a checked len is a root");
    assert!(live(params[3]), "%i indexes the returned extract");
}

#[test]
fn classic_liveness_gens_every_array_operand() {
    let (program, stage, callee) = parse();
    let result = DenseLiveness::<_>::new(&program)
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
