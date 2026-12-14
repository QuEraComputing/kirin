//! Backward boundary packets and context-specific inspection.
use kirin::prelude::*;
use kirin_demand::{Demand, DemandAnalysis};
use kirin_interpreter::{InterpreterError, LinkTarget};
use kirin_test_languages::GraphFunctionLanguage;

type TestStage = StageInfo<GraphFunctionLanguage>;

// This test language has scalar signature types; return-site rules determine
// boundary arity independently, as with the graph multi-result fixtures.
const PROGRAM: &str = r#"
stage @test fn @triple(i64, i64, i64) -> i64;
stage @test fn @main(i64, i64, i64) -> i64;
stage @test fn @branch(i64, i64) -> i64;
stage @test fn @inner(i64, i64) -> i64;
stage @test fn @swap(i64, i64) -> i64;
stage @test fn @split(i64, i64, i64) -> i64;

specialize @test fn @triple(i64, i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64, %c: i64) {
    ret %c, %a, %b;
  }
}
specialize @test fn @main(i64, i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64, %c: i64) {
    %x, %y, %z = call.named @triple(%a, %b, %c) -> i64, i64, i64;
    ret %x, %y, %z;
  }
}
specialize @test fn @branch(i64, i64) -> i64 cfg {
  ^entry(%value: i64, %cond: i64) {
    cond_br %cond then=^yes(%value) else=^no(%value);
  }
  ^yes(%x: i64) { ret %x; }
  ^no(%y: i64) { ret %y; }
}
specialize @test fn @inner(i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64) {
    ret %b;
  }
}
specialize @test fn @swap(i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64) {
    %x = call.named @inner(%a, %b) -> i64;
    %y = call.named @inner(%b, %a) -> i64;
    ret %x, %y;
  }
}
specialize @test fn @split(i64, i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64, %c: i64) {
    %first, %unused_a, %unused_b = call.named @triple(%a, %b, %c) -> i64, i64, i64;
    %unused_c, %second, %unused_d = call.named @triple(%a, %b, %c) -> i64, i64, i64;
    ret %first, %second;
  }
}
"#;

fn program() -> Program<TestStage> {
    let mut program = Program::new();
    ParseProgramText::parse(&mut program, PROGRAM).unwrap();
    program
}

#[test]
fn output_product_returns_parameter_facts_and_preserves_context_queries() {
    let program = program();
    let outputs: Product<_> = [Demand::Live, Demand::Dead, Demand::Live]
        .into_iter()
        .collect();
    let first = DemandAnalysis::<TestStage>::new(&program)
        .analyze_by_name("test", "main", outputs)
        .unwrap();
    assert_eq!(
        first.response(first.root()).unwrap().as_slice(),
        &[Demand::Dead, Demand::Live, Demand::Live]
    );
    assert!(
        first.contexts().count() >= 2,
        "callee facts remain queryable"
    );

    let outputs: Product<_> = [Demand::Dead, Demand::Live, Demand::Dead]
        .into_iter()
        .collect();
    let second = DemandAnalysis::<TestStage>::new(&program)
        .analyze_by_name("test", "main", outputs)
        .unwrap();
    assert_eq!(
        second.response(second.root()).unwrap().as_slice(),
        &[Demand::Live, Demand::Dead, Demand::Dead]
    );
    assert_ne!(second.root(), first.root());
}

#[test]
fn result_values_preserve_control_roots() {
    let program = program();
    let analyzed = DemandAnalysis::<TestStage>::new(&program)
        .analyze_by_name("test", "branch", [Demand::Dead])
        .unwrap();
    assert_eq!(
        analyzed.response(analyzed.root()).unwrap().as_slice(),
        &[Demand::Dead, Demand::Live]
    );
}

#[test]
fn root_arity_errors_are_reported() {
    let program = program();
    let wrong: Product<Demand> = Product::new();
    assert_eq!(
        DemandAnalysis::<TestStage>::new(&program)
            .analyze_by_name("test", "branch", wrong)
            .err(),
        Some(InterpreterError::ProductArityMismatch {
            expected: 1,
            actual: 0
        }),
    );
}

#[test]
fn call_sites_map_one_callee_parameter_to_different_arguments() {
    let program = program();
    for (outputs, inputs) in [
        ([Demand::Live, Demand::Live], [Demand::Live, Demand::Live]),
        ([Demand::Live, Demand::Dead], [Demand::Dead, Demand::Live]),
        ([Demand::Dead, Demand::Live], [Demand::Live, Demand::Dead]),
    ] {
        let analyzed = DemandAnalysis::<TestStage>::new(&program)
            .analyze_by_name("test", "swap", outputs)
            .unwrap();
        let actual = analyzed.response(analyzed.root()).unwrap();
        assert_eq!(actual.as_slice(), &inputs, "outputs {outputs:?}");
    }
}

#[test]
fn distinct_output_requests_have_separate_callee_summaries() {
    use Demand::{Dead, Live};

    let program = program();
    let stage = program.stage_by_name("test").unwrap();
    let function = program.lookup_function_by_name("triple").unwrap();
    let target = LinkTarget {
        stage,
        specialization: program
            .unique_live_specialization::<GraphFunctionLanguage>(function, stage)
            .unwrap(),
    };
    let analyzed = DemandAnalysis::<TestStage>::new(&program)
        .analyze_by_name("test", "split", [Live, Live])
        .unwrap();

    assert_eq!(
        analyzed.response(analyzed.root()).unwrap().as_slice(),
        &[Live, Dead, Live],
    );
    let summaries: Vec<_> = analyzed
        .contexts_of(target)
        .map(|key| analyzed.response(key).unwrap())
        .collect();
    assert_eq!(summaries.len(), 2);
    assert!(
        summaries
            .iter()
            .any(|facts| facts.as_slice() == [Dead, Dead, Live])
    );
    assert!(
        summaries
            .iter()
            .any(|facts| facts.as_slice() == [Live, Dead, Dead])
    );
}

#[test]
fn digraph_yields_route_demand_to_ports_and_callers() {
    use Demand::{Dead, Live};
    let mut program = Program::<TestStage>::new();
    ParseProgramText::parse(
        &mut program,
        r#"
stage @test fn @graph(i64, i64, i64) -> i64;
stage @test fn @caller(i64, i64, i64) -> i64;
specialize @test fn @graph(i64, i64, i64) -> i64 digraph ^g(%x: i64, %y: i64, %z: i64) {
  %sum = add %x, %z -> i64;
  yield %sum, %y, %sum;
}
specialize @test fn @caller(i64, i64, i64) -> i64 block ^body(%a: i64, %b: i64, %c: i64) {
  %unused, %first, %second = call.named @graph(%b, %c, %a) -> i64, i64, i64;
  ret %first, %second;
}
"#,
    )
    .unwrap();

    for (outputs, inputs) in [
        ([Live, Dead, Dead], [Live, Dead, Live]),
        ([Dead, Dead, Live], [Live, Dead, Live]),
        ([Dead, Live, Dead], [Dead, Live, Dead]),
        ([Dead, Dead, Dead], [Dead, Dead, Dead]),
    ] {
        let analyzed = DemandAnalysis::<TestStage>::new(&program)
            .analyze_by_name("test", "graph", outputs)
            .unwrap();
        assert_eq!(
            analyzed.response(analyzed.root()).unwrap().as_slice(),
            &inputs
        );
    }
    for (outputs, inputs) in [
        ([Live, Dead], [Dead, Dead, Live]),
        ([Dead, Live], [Live, Live, Dead]),
    ] {
        let analyzed = DemandAnalysis::<TestStage>::new(&program)
            .analyze_by_name("test", "caller", outputs)
            .unwrap();
        assert_eq!(
            analyzed.response(analyzed.root()).unwrap().as_slice(),
            &inputs
        );
    }
    assert_eq!(
        DemandAnalysis::<TestStage>::new(&program)
            .analyze_by_name("test", "graph", [Live])
            .err(),
        Some(InterpreterError::ProductArityMismatch {
            expected: 3,
            actual: 1
        }),
    );
}
