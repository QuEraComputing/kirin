//! A statement field of type `Body` holds a Block, a CFG, a DiGraph or an
//! UnGraph. These tests run `BodyFieldLanguage` through the walk accessors,
//! the builder, `same_op`, the Rewriter and the concrete interpreter.

use kirin::prelude::*;
use kirin_arith::{ArithConversionError, interpreter::DivisionByZero};
use kirin_interpreter::{ConcreteInterpreter, InterpreterError, SameStageLinker, expect_single};
use kirin_ir::{IRMap, Rewriter};
use kirin_test_languages::BodyFieldLanguage;

type L = StageInfo<BodyFieldLanguage>;

/// One function per body kind. `@main` owns a nested DiGraph through `region`.
const PROGRAM: &str = r#"
stage @test fn @by_block(i64, i64) -> i64;
stage @test fn @by_cfg(i64, i64) -> i64;
stage @test fn @by_digraph(i64, i64) -> i64;
stage @test fn @main(i64) -> i64;

specialize @test fn @by_block(i64, i64) -> i64 {
  block ^body(%x: i64, %y: i64) {
    %s = sub %x, %y -> i64;
    ret %s;
  }
}

specialize @test fn @by_cfg(i64, i64) -> i64 {
  ^entry(%x: i64, %y: i64) {
    %s = add %x, %y -> i64;
    ret %s;
  }
}

specialize @test fn @by_digraph(i64, i64) -> i64 {
  digraph ^g0(%x: i64, %y: i64) {
    %s = mul %x, %y -> i64;
    yield %s;
  }
}

specialize @test fn @main(i64) -> i64 {
  ^entry(%x: i64) {
    region block ^inner(%a: i64) {
      %b = add %a, %a -> i64;
      ret %b;
    };
    region cfg {
      ^only(%c: i64) {
        ret %c;
      }
    };
    region digraph ^g1(%p: i64) {
      %q = neg %p -> i64;
      yield %q;
    };
    ret %x;
  }
}
"#;

fn parse() -> Program<L> {
    let mut program: Program<L> = Program::new();
    program.parse(PROGRAM).expect("program parses");
    program
}

/// Return the body that the specialization of `name` holds in its `Body` field.
fn function_body(program: &Program<L>, name: &str) -> (Statement, Body) {
    let stage_id = program.stage_by_name("test").expect("stage exists");
    let function = program
        .resolve_staged_function(name, stage_id)
        .expect("function exists");
    let stage = program.stage(stage_id).expect("stage info exists");
    let definition = *function.expect_info(stage).specializations()[0].definition();
    let BodyFieldLanguage::Function { body, .. } = definition.definition(stage) else {
        panic!("@{name} is a Function");
    };
    (definition, *body)
}

fn stage(program: &mut Program<L>) -> &mut L {
    let id = program.stage_by_name("test").expect("stage exists");
    program.stage_mut(id).expect("stage info exists")
}

/// Return each `region` statement in `@main` with its body, in order.
fn regions(program: &Program<L>) -> Vec<(Statement, Body)> {
    let (_, body) = function_body(program, "main");
    let Body::CFG(cfg) = body else {
        panic!("@main has a CFG body");
    };
    let stage = program
        .stage(program.stage_by_name("test").unwrap())
        .unwrap();
    let entry = cfg.blocks(stage).next().expect("@main has an entry block");
    entry
        .statements(stage)
        .filter_map(|stmt| match stmt.definition(stage) {
            BodyFieldLanguage::Region { body } => Some((stmt, *body)),
            _ => None,
        })
        .collect()
}

/// Return the keyword of the body kind that `body` holds.
fn kind(body: Body) -> &'static str {
    match body {
        Body::Block(_) => "block",
        Body::CFG(_) => "cfg",
        Body::DiGraph(_) => "digraph",
        Body::UnGraph(_) => "ungraph",
    }
}

#[test]
fn parser_picks_the_body_kind_from_the_keyword() {
    let program = parse();
    assert_eq!(kind(function_body(&program, "by_block").1), "block");
    assert_eq!(kind(function_body(&program, "by_cfg").1), "cfg");
    assert_eq!(kind(function_body(&program, "by_digraph").1), "digraph");
    let kinds: Vec<_> = regions(&program)
        .into_iter()
        .map(|(_, body)| kind(body))
        .collect();
    assert_eq!(
        kinds,
        ["block", "cfg", "digraph"],
        "a one-block `cfg` stays a CFG and a `block` stays a Block"
    );
}

#[test]
fn printer_writes_each_body_kind_with_its_keyword() {
    let printed = parse().sprint();
    for expected in [
        "@by_block (i64, i64) -> i64 {\n  block ^body(%x: i64, %y: i64) {",
        "@by_cfg (i64, i64) -> i64 {\n  ^entry(%x: i64, %y: i64) {",
        "@by_digraph (i64, i64) -> i64 {\n  digraph ^g0(%x: i64, %y: i64) {",
        "region block ^inner(%a: i64) {",
        "region cfg {",
        "region digraph ^g1(%p: i64) {",
    ] {
        assert!(
            printed.contains(expected),
            "expected {expected:?} in printed program:\n{printed}"
        );
    }
}

#[test]
fn walk_accessors_yield_the_handle_of_the_held_kind() {
    let program = parse();
    let stage = program
        .stage(program.stage_by_name("test").unwrap())
        .unwrap();
    for (stmt, body) in regions(&program) {
        let definition = stmt.definition(stage);
        let blocks: Vec<_> = definition.blocks().copied().map(Body::from).collect();
        let cfgs: Vec<_> = definition.cfgs().copied().map(Body::from).collect();
        let digraphs: Vec<_> = definition.digraphs().copied().map(Body::from).collect();
        let ungraphs: Vec<_> = definition.ungraphs().copied().map(Body::from).collect();
        let all: Vec<_> = [blocks, cfgs, digraphs, ungraphs].concat();
        assert_eq!(all, [body], "exactly one accessor yields the body");
    }
}

#[test]
fn mutable_walk_accessors_reach_the_held_handle() {
    let mut program = parse();
    let (stmt, body) = regions(&program)[1];
    let Body::CFG(cfg) = body else {
        panic!("the second region holds a CFG");
    };
    let stage = stage(&mut program);
    let mut definition = stmt.definition(stage).clone();
    assert_eq!(
        definition.cfgs_mut().map(|cfg| *cfg).collect::<Vec<_>>(),
        [cfg]
    );
    assert_eq!(definition.blocks_mut().count(), 0);
}

#[test]
fn builder_builds_a_statement_with_a_body_field() {
    let mut stage = BuilderStageInfo::<BodyFieldLanguage>::default();
    let graph = stage.digraph().new();
    // The builder takes `impl Into<Body>`, so a `DiGraph` goes in directly.
    let region = BodyFieldLanguage::op_region(&mut stage, graph);
    let stage = stage.finalize().expect("stage finalizes");
    let definition = Statement::from(region).definition(&stage);
    assert_eq!(
        *definition,
        BodyFieldLanguage::Region {
            body: Body::DiGraph(graph)
        }
    );
    assert_eq!(definition.digraphs().copied().collect::<Vec<_>>(), [graph]);
}

#[test]
fn same_op_compares_the_body_kind() {
    let program = parse();
    let stage = program
        .stage(program.stage_by_name("test").unwrap())
        .unwrap();
    let regions = regions(&program);
    let block = regions[0].0.definition(stage);
    let cfg = regions[1].0.definition(stage);
    let mut same_symbol = |a: Symbol, b: Symbol| a == b;
    assert!(block.same_op(block, &mut same_symbol));
    assert!(!block.same_op(cfg, &mut same_symbol));
}

#[test]
fn rewriter_clones_and_erases_a_body_field() {
    let mut program = parse();
    let (stmt, body) = regions(&program)[2];
    let Body::DiGraph(graph) = body else {
        panic!("the third region holds a DiGraph");
    };
    let stage = stage(&mut program);
    let mut rewriter = Rewriter::new(stage);
    let mut map = IRMap::default();
    let copy = rewriter.clone_statement(stmt, &mut map).unwrap();
    rewriter.insert(InsertionPoint::After(stmt), copy).unwrap();
    let BodyFieldLanguage::Region {
        body: Body::DiGraph(graph_copy),
    } = *copy.definition(rewriter.stage())
    else {
        panic!("the copy holds a DiGraph");
    };
    assert_ne!(graph_copy, graph, "the copy owns a fresh graph");
    assert_eq!(
        graph_copy.expect_info(rewriter.stage()).parent(),
        Some(copy),
        "the copy adopts its graph"
    );
    assert_eq!(
        graph_copy.expect_info(rewriter.stage()).members().count(),
        1
    );
    rewriter.erase_statement(stmt).unwrap();
    drop(rewriter);
    assert!(
        graph.get_info(stage).is_none(),
        "erasing the owner erases its graph"
    );
    kirin_ir::verify_derived(stage).unwrap();
}

/// Hold every error that the concrete interpreter can raise in these tests.
/// The fields appear only in the `Debug` output of a failed test.
#[derive(Debug)]
#[allow(dead_code)]
enum TestError {
    Core(InterpreterError),
    ArithConversion(ArithConversionError),
    DivisionByZero,
}

impl From<ArithConversionError> for TestError {
    fn from(error: ArithConversionError) -> Self {
        Self::ArithConversion(error)
    }
}

impl From<InterpreterError> for TestError {
    fn from(error: InterpreterError) -> Self {
        Self::Core(error)
    }
}

impl From<DivisionByZero> for TestError {
    fn from(_: DivisionByZero) -> Self {
        Self::DivisionByZero
    }
}

impl From<std::convert::Infallible> for TestError {
    fn from(never: std::convert::Infallible) -> Self {
        match never {}
    }
}

#[test]
fn a_call_runs_each_body_kind_through_callable_body() {
    let program = parse();
    let mut interp: ConcreteInterpreter<'_, L, i64, TestError, SameStageLinker> =
        ConcreteInterpreter::new(&program).with_linker(SameStageLinker);
    let mut call = |name: &str| {
        expect_single::<_, TestError>(
            interp
                .call_by_name("test", name, [6, 4])
                .expect("call succeeds"),
        )
        .unwrap()
    };
    assert_eq!(call("by_block"), 2);
    assert_eq!(call("by_cfg"), 10);
    assert_eq!(call("by_digraph"), 24);
}
