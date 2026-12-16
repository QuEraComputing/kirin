use super::*;
use kirin_interpreter::ConcreteInterpreter;

#[test]
fn new_workloads_execute_against_independent_oracle() {
    let suite = common::spec::Suite::load();
    for name in ["loop", "calls", "calls_same", "recursion"] {
        let mut ir = IR::new();
        ir.parse(&workload::workload(name, 4)).unwrap();
        let family = suite.family(name, 4);
        for input in &suite.samples {
            let mut interpreter: ConcreteInterpreter<'_, _, i64, InterpreterError> =
                ConcreteInterpreter::new(&ir);
            let args = [
                input.x,
                input.y,
                i64::from(input.outer),
                i64::from(input.inner),
            ];
            let actual = expect_single::<i64, InterpreterError>(
                interpreter.call_by_name("test", "benchmark", args).unwrap(),
            )
            .unwrap();
            let (path, expected) = family.expected(4, input);
            assert_eq!(actual, expected, "{name}/{path} differs from the oracle");
        }
    }
}

#[test]
fn nonreturning_root_projects_to_bottom() {
    let mut ir = IR::new();
    ir.parse(
        "
        stage @test fn @benchmark(i64) -> i64;
        specialize @test fn @benchmark(i64) -> i64 cfg {
          ^entry(%x: i64) { br ^loop(); }
          ^loop() { br ^loop(); }
        }
        ",
    )
    .unwrap();

    let analysis = ConstProp::<_, i64, InterpreterError>::new(&ir)
        .analyze_by_name("test", "benchmark", [V::Const(1)])
        .unwrap();
    assert!(analysis.response(analysis.root()).is_none());
    assert_eq!(project(Ok(analysis)), json!("bottom"));
}
