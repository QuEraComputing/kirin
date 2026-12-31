//! Acceptance tests for the common callable-root protocol used by both
//! backward engines.

use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_demand::{Demand, DemandAnalysis};
use kirin_interpreter::{
    Body, Callee, CrossStageLinker, InterpreterError, LinkTarget, Linker, SameStageLinker,
};
use kirin_liveness::DenseLiveness;
use kirin_test_languages::GraphFunctionLanguage;

type TestStage = StageInfo<GraphFunctionLanguage>;

const BLOCK_PROGRAM: &str = r#"
stage @test fn @linear(i64) -> i64;
stage @test fn @main(i64) -> i64;

specialize @test fn @linear(i64) -> i64 block ^body(%x: i64) {
  %y = neg %x -> i64;
  ret %y;
}

specialize @test fn @main(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %y = call.named @linear(%x) -> i64;
    ret %y;
  }
}
"#;

const CROSS_STAGE_PROGRAM: &str = r#"
stage @source fn @linear(i64) -> i64;
stage @lowered fn @linear(i64) -> i64;

specialize @lowered fn @linear(i64) -> i64 block ^body(%x: i64) {
  ret %x;
}
"#;

const GRAPH_PROGRAM: &str = r#"
stage @test fn @directed(i64) -> i64;
stage @test fn @undirected(i64) -> i64;

specialize @test fn @directed(i64) -> i64 digraph ^graph(%x: i64) {
  %y = neg %x -> i64;
  yield %y;
}

specialize @test fn @undirected(i64) -> i64 ungraph ^graph(%x: i64) {
  %y = neg %x -> i64;
}
"#;

const AMBIGUOUS_PROGRAM: &str = r#"
stage @test fn @ambiguous(i64, i64) -> i64;

specialize @test fn @ambiguous(i64, f64) -> i64 {
  block ^first(%x: i64, %y: f64) {
    ret %x;
  }
}

specialize @test fn @ambiguous(i64, i64) -> i64 {
  block ^second(%x: i64, %y: i64) {
    ret %x;
  }
}
"#;

fn parse(source: &str) -> Program<TestStage> {
    let mut program = Program::new();
    ParseProgramText::parse(&mut program, source).expect("program parses");
    program
}

fn function_callee(program: &Program<TestStage>, name: &str) -> (CompileStage, Callee) {
    let stage = program.stage_by_name("test").expect("stage exists");
    let function = program
        .lookup_function_by_name(name)
        .expect("function exists");
    (stage, Callee::Function(function))
}

/// Try to add `definition` as another specialization of `specialization`'s
/// staged function.
fn specialize_with(
    program: &mut Program<TestStage>,
    stage: CompileStage,
    specialization: SpecializedFunction,
    definition: Statement,
) -> Result<SpecializedFunction, SpecializeError> {
    program
        .stage_mut(stage)
        .unwrap()
        .with_builder(|b| {
            b.specialize()
                .staged_func(specialization.id().0)
                .definition(definition)
                .new()
        })
        .expect("specializing creates no SSA values")
}

fn all_callee_variants(program: &Program<TestStage>) -> (CompileStage, [Callee; 4]) {
    let stage = program.stage_by_name("test").expect("stage exists");
    let info = program.stage(stage).expect("stage info exists");
    let symbol = info.symbol_table().lookup("linear").expect("symbol exists");
    let function = program
        .lookup_function_by_name("linear")
        .expect("function exists");
    let staged = program
        .resolve_staged_function("linear", stage)
        .expect("staged function exists");
    let specialized = staged
        .get_info(info)
        .expect("staged function info exists")
        .unique_live_specialization()
        .expect("one live specialization");
    (
        stage,
        [
            Callee::Named(symbol),
            Callee::Function(function),
            Callee::Staged(staged),
            Callee::Specialized(specialized),
        ],
    )
}

#[test]
fn every_callee_variant_uses_the_same_backward_root_protocol() {
    let program = parse(BLOCK_PROGRAM);
    let (stage, callees) = all_callee_variants(&program);

    for callee in callees {
        let demand = DemandAnalysis::<TestStage>::new(&program)
            .analyze(stage, callee, [Demand::Live])
            .expect("demand succeeds");
        let root = demand.root();
        let demand_target = demand.callable_of(root).expect("root context is selected");
        assert!(matches!(demand_target.body(&program), Ok(Body::Block(_))));

        let dense = DenseLiveness::<TestStage>::new(&program)
            .analyze(stage, callee)
            .expect("dense succeeds");
        assert_eq!(*dense.root(), demand_target);
    }
}

#[derive(Clone, Copy)]
struct RejectingLinker;

impl Linker<TestStage> for RejectingLinker {
    fn resolve(
        &self,
        _program: &Program<TestStage>,
        _lookup_stage: CompileStage,
        _callee: &Callee,
    ) -> Result<LinkTarget, InterpreterError> {
        Err(InterpreterError::Custom("rejecting linker reached"))
    }
}

#[test]
fn no_callee_variant_bypasses_the_configured_linker() {
    let program = parse(BLOCK_PROGRAM);
    let (stage, callees) = all_callee_variants(&program);

    for callee in callees {
        let demand_error = DemandAnalysis::<TestStage>::new(&program)
            .with_linker(RejectingLinker)
            .analyze(stage, callee, [Demand::Live])
            .err()
            .expect("demand must use the linker");
        assert_eq!(
            demand_error,
            InterpreterError::Custom("rejecting linker reached")
        );

        let dense_error = DenseLiveness::<TestStage>::new(&program)
            .with_linker(RejectingLinker)
            .analyze(stage, callee)
            .err()
            .expect("dense must use the linker");
        assert_eq!(
            dense_error,
            InterpreterError::Custom("rejecting linker reached")
        );
    }
}

#[test]
fn cross_stage_linking_discovers_the_body_at_the_target_stage() {
    let program = parse(CROSS_STAGE_PROGRAM);
    let source = program.stage_by_name("source").expect("source exists");
    let lowered = program.stage_by_name("lowered").expect("lowered exists");
    let function = program
        .lookup_function_by_name("linear")
        .expect("function exists");
    let callee = Callee::Function(function);

    assert!(matches!(
        DemandAnalysis::<TestStage>::new(&program).analyze(source, callee, [Demand::Live]),
        Err(InterpreterError::MissingSpecialization(_))
    ));
    assert!(matches!(
        DenseLiveness::<TestStage>::new(&program).analyze(source, callee),
        Err(InterpreterError::MissingSpecialization(_))
    ));

    let demand = DemandAnalysis::<TestStage>::new(&program)
        .with_linker(CrossStageLinker)
        .analyze(source, callee, [Demand::Live])
        .expect("cross-stage demand succeeds");
    let root = demand.root();
    let demand_target = demand.callable_of(root).expect("root context is selected");
    let dense = DenseLiveness::<TestStage>::new(&program)
        .with_linker(CrossStageLinker)
        .analyze(source, callee)
        .expect("cross-stage dense succeeds");
    assert_eq!(demand_target.stage, lowered);
    assert!(matches!(demand_target.body(&program), Ok(Body::Block(_))));
    assert_eq!(*dense.root(), demand_target);
}

#[derive(Clone, Copy)]
struct FixedTargetLinker(LinkTarget);

impl Linker<TestStage> for FixedTargetLinker {
    fn resolve(
        &self,
        _program: &Program<TestStage>,
        _lookup_stage: CompileStage,
        _callee: &Callee,
    ) -> Result<LinkTarget, InterpreterError> {
        Ok(self.0)
    }
}

#[test]
fn a_non_callable_statement_cannot_define_a_specialization() {
    let mut program = parse(BLOCK_PROGRAM);
    let (stage, callee) = function_callee(&program, "linear");
    let target = SameStageLinker
        .resolve(&program, stage, &callee)
        .expect("function resolves");
    let info = program.stage(stage).expect("stage info exists");
    let definition = *target.specialization.get_info(info).unwrap().definition();
    let body = match definition.definition(info) {
        GraphFunctionLanguage::LinearFunction { body, .. } => *body,
        other => panic!("expected linear function, got {other:?}"),
    };
    let non_callable = body
        .statements(info)
        .next()
        .expect("body contains an arithmetic statement");

    // The definition statement owns the signature, so a statement that
    // declares none never becomes a specialization: the engines cannot be
    // handed one.
    assert!(matches!(
        specialize_with(&mut program, stage, target.specialization, non_callable),
        Err(SpecializeError::MissingSignature(stmt)) if stmt == non_callable
    ));

    DemandAnalysis::<TestStage>::new(&program)
        .analyze(stage, callee, [Demand::Live])
        .expect("the original specialization is untouched");
    DenseLiveness::<TestStage>::new(&program)
        .analyze(stage, callee)
        .expect("the original specialization is untouched");
}

#[test]
fn a_resolved_bodiless_definition_is_reported_by_shared_body_discovery() {
    let mut program = parse(BLOCK_PROGRAM);
    let (stage, callee) = function_callee(&program, "linear");
    let target = SameStageLinker
        .resolve(&program, stage, &callee)
        .expect("function resolves");

    // A signature does not imply a callable body: a declaration is a valid
    // specialization definition that body discovery must still reject.
    let declaration = program
        .stage_mut(stage)
        .unwrap()
        .with_builder(|b| {
            let declaration = b
                .statement()
                .definition(GraphFunctionLanguage::Declaration {
                    sig: Signature::new()
                        .takes([ArithType::I64])
                        .returns(ArithType::I64),
                })
                .new();
            let Err(SpecializeError::Duplicate(conflict)) = b
                .specialize()
                .staged_func(target.specialization.id().0)
                .definition(declaration)
                .new()
            else {
                panic!("the existing specialization holds this signature");
            };
            b.redefine_specialization(conflict)
                .expect("a declaration is a valid specialization definition");
            declaration
        })
        .expect("the session builds valid IR");

    let demand_error = DemandAnalysis::<TestStage>::new(&program)
        .analyze(stage, callee, [Demand::Live])
        .err()
        .expect("a bodiless definition must fail");
    assert_eq!(demand_error, InterpreterError::NotCallable(declaration));

    let dense_error = DenseLiveness::<TestStage>::new(&program)
        .analyze(stage, callee)
        .err()
        .expect("a bodiless definition must fail");
    assert_eq!(dense_error, InterpreterError::NotCallable(declaration));
}

#[test]
fn specialized_handles_are_validated_before_accepting_a_candidate_stage() {
    let program = parse(CROSS_STAGE_PROGRAM);
    let source = program.stage_by_name("source").unwrap();
    let lowered = program.stage_by_name("lowered").unwrap();
    let function = program.lookup_function_by_name("linear").unwrap();
    let target = SameStageLinker
        .resolve(&program, lowered, &Callee::Function(function))
        .unwrap();
    let callee = Callee::Specialized(target.specialization);

    assert!(SameStageLinker.resolve(&program, source, &callee).is_err());
    assert_eq!(
        CrossStageLinker.resolve(&program, source, &callee).unwrap(),
        target
    );
    let demand = DemandAnalysis::<TestStage>::new(&program)
        .with_linker(CrossStageLinker)
        .analyze(source, callee, [Demand::Live])
        .unwrap();
    let dense = DenseLiveness::<TestStage>::new(&program)
        .with_linker(CrossStageLinker)
        .analyze(source, callee)
        .unwrap();
    assert_eq!(demand.callable_of(demand.root()), Some(target));
    assert_eq!(*dense.root(), target);
}

#[test]
fn malformed_custom_targets_return_errors_without_panicking() {
    let mut program = parse(CROSS_STAGE_PROGRAM);
    let source = program.stage_by_name("source").unwrap();
    let lowered = program.stage_by_name("lowered").unwrap();
    let function = program.lookup_function_by_name("linear").unwrap();
    let callee = Callee::Function(function);
    let target = SameStageLinker.resolve(&program, lowered, &callee).unwrap();

    let mut foreign_stages = kirin::ir::Arena::<CompileStage, ()>::default();
    for _ in program.stages() {
        let _ = foreign_stages.alloc(());
    }
    let missing_stage = foreign_stages.next_id();
    for (stage, expected) in [
        (missing_stage, InterpreterError::MissingStage(missing_stage)),
        (
            source,
            InterpreterError::MissingSpecializationRecord(target.specialization),
        ),
    ] {
        let linker = FixedTargetLinker(LinkTarget { stage, ..target });
        assert_eq!(
            DemandAnalysis::<TestStage>::new(&program)
                .with_linker(linker)
                .analyze(source, callee, [Demand::Live])
                .err()
                .unwrap(),
            expected
        );
        assert_eq!(
            DenseLiveness::<TestStage>::new(&program)
                .with_linker(linker)
                .analyze(source, callee)
                .err()
                .unwrap(),
            expected
        );
    }

    // A statement the stage does not hold cannot be registered as a
    // definition, so no specialization record can point at one.
    let missing_definition = program.stage(lowered).unwrap().statement_arena().next_id();
    assert!(matches!(
        specialize_with(&mut program, lowered, target.specialization, missing_definition),
        Err(SpecializeError::UnknownDefinition(stmt)) if stmt == missing_definition
    ));
}

/// An undirected graph says nothing about which way values flow, so demand
/// treats everything in an `UnGraph` body as demanded: the parameter `%x`
/// and the result `%y`, though nothing reads `%y`.
#[test]
fn demand_treats_everything_in_an_ungraph_root_as_demanded() {
    let program = parse(GRAPH_PROGRAM);
    let (stage, callee) = function_callee(&program, "undirected");
    let demand = DemandAnalysis::<TestStage>::new(&program)
        .analyze(stage, callee, [Demand::Live])
        .expect("demand analyzes an ungraph root");
    let root = demand.root();
    assert_eq!(demand.response(root).unwrap().as_slice(), &[Demand::Live]);
    let target = demand.callable_of(root).expect("root context is selected");
    let Ok(Body::UnGraph(graph)) = target.body(&program) else {
        panic!("@undirected has an ungraph body")
    };
    let info = program.stage(stage).expect("stage info exists");
    let values: Vec<SSAValue> = Body::UnGraph(graph)
        .statements(info)
        .expect("the graph is live")
        .flat_map(|stmt| {
            stmt.expect_info(info)
                .definition()
                .results()
                .copied()
                .map(SSAValue::from)
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(values.len(), 1, "%y");
    assert_eq!(demand.fact(root, values[0]), Some(&Demand::Live));
}

#[test]
fn unsupported_graph_roots_fail_dense_liveness_instead_of_producing_empty_facts() {
    let program = parse(GRAPH_PROGRAM);

    for name in ["directed", "undirected"] {
        let (stage, callee) = function_callee(&program, name);
        let dense_error = DenseLiveness::<TestStage>::new(&program)
            .analyze(stage, callee)
            .err()
            .expect("graph liveness is not implemented");
        assert!(matches!(
            dense_error,
            InterpreterError::NoDefaultWalker(Body::DiGraph(_) | Body::UnGraph(_))
        ));
    }
}

#[test]
fn linker_resolution_errors_propagate_from_both_backward_engines() {
    let program = parse(BLOCK_PROGRAM);
    let stage = program.stage_by_name("test").expect("stage exists");
    let missing = Callee::Named(Symbol::from(usize::MAX));

    assert!(matches!(
        DemandAnalysis::<TestStage>::new(&program).analyze(stage, missing, [Demand::Live]),
        Err(InterpreterError::MissingCallSymbol(_))
    ));
    assert!(matches!(
        DenseLiveness::<TestStage>::new(&program).analyze(stage, missing),
        Err(InterpreterError::MissingCallSymbol(_))
    ));

    let ambiguous_program = parse(AMBIGUOUS_PROGRAM);
    let (ambiguous_stage, ambiguous) = function_callee(&ambiguous_program, "ambiguous");
    assert!(matches!(
        DemandAnalysis::<TestStage>::new(&ambiguous_program).analyze(
            ambiguous_stage,
            ambiguous,
            [Demand::Live]
        ),
        Err(InterpreterError::AmbiguousSpecialization { count: 2, .. })
    ));
    assert!(matches!(
        DenseLiveness::<TestStage>::new(&ambiguous_program).analyze(ambiguous_stage, ambiguous),
        Err(InterpreterError::AmbiguousSpecialization { count: 2, .. })
    ));
}
