use kirin::prelude::*;
use kirin_arith::{Arith, ArithType};
use kirin_cf::ControlFlow;
use kirin_function::{Call, Return};
use kirin_interpreter::{Callee, CrossStageLinker, Linker, SameStageLinker};
use kirin_purity::{Purity, PurityAnalysis, PurityOp, PurityRule};
use kirin_scf::StructuredControlFlow;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser)]
#[kirin(builders, type = ArithType)]
enum TestDialect {
    #[chumsky(format = "fn {:name}{sig} {body:callable}")]
    Function {
        #[kirin(callable_body)]
        body: CFG,
        sig: Signature<ArithType>,
    },
    #[chumsky(format = "fn {:name}{sig} {body:callable}")]
    GraphFunction {
        #[kirin(callable_body)]
        body: DiGraph,
        sig: Signature<ArithType>,
    },
    #[wraps]
    Arith(Arith<ArithType>),
    #[wraps]
    Cf(ControlFlow<ArithType>),
    #[wraps]
    Scf(StructuredControlFlow<ArithType>),
    #[wraps]
    Call(Call<ArithType>),
    #[wraps]
    Return(Return<ArithType>),
}

impl PurityOp for TestDialect {
    fn purity_rule(&self) -> PurityRule {
        match self {
            Self::Function { .. } | Self::GraphFunction { .. } => PurityRule::Local,
            Self::Arith(op) => op.purity_rule(),
            Self::Cf(op) => op.purity_rule(),
            Self::Scf(op) => op.purity_rule(),
            Self::Call(op) => op.purity_rule(),
            Self::Return(op) => op.purity_rule(),
        }
    }
}

type TestProgram = Program<StageInfo<TestDialect>>;

fn parse(source: &str) -> TestProgram {
    let mut program = TestProgram::new();
    ParseProgramText::parse(&mut program, source).unwrap();
    program
}

fn callee(program: &TestProgram, name: &str) -> Callee {
    Callee::Function(program.lookup_function_by_name(name).unwrap())
}

#[test]
fn proves_direct_calls_and_checks_transitive_traps() {
    let program = parse(
        r#"
stage @test fn @caller(i64) -> i64;
stage @test fn @total(i64) -> i64;
stage @test fn @traps(i64) -> i64;
stage @test fn @external(i64) -> i64;
specialize @test fn @caller(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = call.named @total(%x) -> i64;
    %b = call.named @traps(%x) -> i64;
    %c = call.named @external(%x) -> i64;
    ret %x;
  }
}
specialize @test fn @total(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = add %x, %x -> i64;
    ret %a;
  }
}
specialize @test fn @traps(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = div %x, %x -> i64;
    ret %a;
  }
}
"#,
    );
    let stage = program.stage_by_name("test").unwrap();
    let caller = callee(&program, "caller");
    let target = SameStageLinker.resolve(&program, stage, &caller).unwrap();
    let Body::CFG(cfg) = target.body(&program).unwrap() else {
        panic!("expected CFG")
    };
    let info = program.stage(stage).unwrap();
    let entry = cfg.blocks(info).next().unwrap();
    let mut calls = entry.statements(info);
    let mut analysis = PurityAnalysis::new(&program);
    assert_eq!(analysis.analyze(stage, caller), Purity::Unproven);
    assert_eq!(
        analysis.analyze_call(stage, calls.next().unwrap()),
        Purity::Pure
    );
    assert_eq!(
        analysis.analyze_call(stage, calls.next().unwrap()),
        Purity::Unproven
    );
    assert_eq!(
        analysis.analyze_call(stage, calls.next().unwrap()),
        Purity::Unproven
    );
}

#[test]
fn checks_reachable_cfg_cycles_and_both_structured_arms() {
    let program = parse(
        r#"
stage @test fn @branch(i64) -> i64;
stage @test fn @loop(i64) -> i64;
stage @test fn @nested(i64) -> i64;
specialize @test fn @branch(i64) -> i64 cfg {
  ^entry(%x: i64) { cond_br %x then=^yes() else=^no(); }
  ^yes() { ret %x; }
  ^no() { ret %x; }
  ^unreachable() { br ^unreachable(); }
}
specialize @test fn @loop(i64) -> i64 cfg {
  ^entry(%x: i64) { br ^forever(); }
  ^forever() { br ^forever(); }
}
specialize @test fn @nested(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %out = if %x then block ^yes() { yield %x; } else block ^no() {
      %a = call.named @loop(%x) -> i64;
      yield %a;
    } -> i64;
    ret %out;
  }
}
"#,
    );
    let stage = program.stage_by_name("test").unwrap();
    let mut analysis = PurityAnalysis::new(&program);
    assert_eq!(
        analysis.analyze(stage, callee(&program, "branch")),
        Purity::Pure
    );
    assert_eq!(
        analysis.analyze(stage, callee(&program, "nested")),
        Purity::Unproven
    );
    assert_eq!(
        analysis.analyze(stage, callee(&program, "loop")),
        Purity::Unproven
    );
}

#[test]
fn keeps_recursive_calls_unproven_and_honors_linker_policy() {
    let program = parse(
        r#"
stage @source fn @top(i64) -> i64;
stage @source fn @helper(i64) -> i64;
stage @source fn @recursive(i64) -> i64;
stage @lowered fn @helper(i64) -> i64;
specialize @source fn @top(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = call.named @helper(%x) -> i64;
    ret %a;
  }
}

specialize @source fn @recursive(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = call.named @recursive(%x) -> i64;
    ret %a;
  }
}
specialize @lowered fn @helper(i64) -> i64 cfg {
  ^entry(%x: i64) { ret %x; }
}
"#,
    );
    let source = program.stage_by_name("source").unwrap();
    let root = callee(&program, "top");
    let mut analysis = PurityAnalysis::new(&program);
    assert_eq!(analysis.analyze(source, root), Purity::Unproven);

    let mut analysis = analysis.with_linker(CrossStageLinker);
    assert_eq!(analysis.analyze(source, root), Purity::Pure);
    assert_eq!(
        analysis.analyze(source, callee(&program, "recursive")),
        Purity::Unproven
    );
}

#[test]
fn proves_acyclic_graph_bodies_and_rejects_graph_cycles() {
    let program = parse(
        r#"
stage @test fn @dag(i64) -> i64;
stage @test fn @cycle(i64) -> i64;
specialize @test fn @dag(i64) -> i64 digraph ^graph(%x: i64) {
  %y = add %x, %x -> i64;
  yield %y;
}
specialize @test fn @cycle(i64) -> i64 digraph ^graph(%x: i64) {
  %y = add %z, %x -> i64;
  %z = add %y, %x -> i64;
  yield %z;
}
"#,
    );
    let stage = program.stage_by_name("test").unwrap();
    let mut analysis = PurityAnalysis::new(&program);
    assert_eq!(
        analysis.analyze(stage, callee(&program, "dag")),
        Purity::Pure
    );
    assert_eq!(
        analysis.analyze(stage, callee(&program, "cycle")),
        Purity::Unproven
    );
}
