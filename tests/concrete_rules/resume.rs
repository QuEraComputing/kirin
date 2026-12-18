//! A suspended instruction binds the final product at its original call site.
use super::*;

const WIDE: &str = r#"
stage @test fn @rotate(i64, i64, i64) -> i64, i64, i64;
stage @test fn @main(i64, i64, i64) -> i64, i64, i64;

specialize @test fn @rotate(i64, i64, i64) -> i64, i64, i64 digraph ^g(%x: i64, %y: i64, %z: i64) {
  yield %y, %z, %x;
}
specialize @test fn @main(i64, i64, i64) -> i64, i64, i64 digraph ^h(%x: i64, %y: i64, %z: i64) {
  %a, %b, %c = call.named @rotate(%x, %y, %z) -> i64, i64, i64;
  %d, %e, %f = call.named @rotate(%b, %a, %c) -> i64, i64, i64;
  yield %a, %f, %e;
}
"#;

#[test]
fn wide_results_survive_retries_and_a_second_call() {
    let mut program = Program::<StageInfo<Op>>::new();
    ParseProgramText::parse(&mut program, WIDE).unwrap();
    let result = ConcreteInterpreter::new(&program)
        .with_rules(&mut Counter(&mut Vec::new()))
        .call_by_name("test", "main", [1, 2, 3])
        .unwrap();
    // Counter invokes each rotate twice. First [3,1,2], then [2,1,3].
    assert_eq!(result.as_slice(), &[3, 3, 1]);
}

struct ResumeWith(Result<Step, InterpreterError>);

impl ConcreteRules<Op, Option<Symbol>> for ResumeWith {
    type Value = i64;
    type Error = InterpreterError;
    fn evaluate(&mut self, op: &Op, args: Product<i64>) -> Result<Step, InterpreterError> {
        Counter(&mut Vec::new()).evaluate(op, args)
    }
    fn resume(&mut self, _: Option<Symbol>, _: Product<i64>) -> Result<Step, InterpreterError> {
        std::mem::replace(
            &mut self.0,
            Err(InterpreterError::Custom("unexpected second resume")),
        )
    }
}

fn run_with(resume: Result<Step, InterpreterError>) -> Result<Product<i64>, InterpreterError> {
    let mut program = Program::<StageInfo<Op>>::new();
    ParseProgramText::parse(&mut program, TWICE).unwrap();
    ConcreteInterpreter::new(&program)
        .with_rules(&mut ResumeWith(resume))
        .call_by_name("test", "main", [1])
}

#[test]
fn resumed_result_arity_must_match_the_original_statement() {
    let values = Product::from_vec(vec![1, 2, 3]);
    assert!(matches!(
        run_with(Ok(Step::Values(values))),
        Err(InterpreterError::ProductArityMismatch {
            expected: 1,
            actual: 3
        })
    ));
}

#[test]
fn resume_can_exit_before_the_callers_remaining_operations() {
    let values = Product::from_vec(vec![7]);
    assert_eq!(run_with(Ok(Step::Return(values))).unwrap().as_slice(), &[7]);
    assert!(matches!(
        run_with(Err(InterpreterError::Custom("resume failed"))),
        Err(InterpreterError::Custom("resume failed"))
    ));
}

#[test]
fn prepared_resumption_checks_arity_and_recovers_after_rule_failure() {
    let mut program = Program::<StageInfo<Op>>::new();
    program.parse(TWICE).unwrap();
    let plan = prepared::prepare(&program);
    for step in [
        || Ok(Step::Values(Product::new())),
        || Ok(Step::Return(Product::from_vec(vec![7]))),
        || Err(InterpreterError::Custom("resume failed")),
    ] {
        let expected = run_with(step());
        let result = plan.call(&mut ResumeWith(step()), Product::from_vec(vec![1]));
        assert_eq!(result, expected);
    }
}

#[test]
fn prepared_graph_rejects_resumed_returns_and_preserves_wide_yields() {
    let mut program = Program::<StageInfo<Op>>::new();
    program.parse(WIDE).unwrap();
    let plan = prepared::prepare(&program);
    let args = Product::from_vec(vec![1, 2, 3]);
    let error = plan
        .call(
            &mut ResumeWith(Ok(Step::Return(args.clone()))),
            args.clone(),
        )
        .unwrap_err();
    assert_eq!(
        error,
        InterpreterError::Custom("return bubbled into a digraph body")
    );
    let result = plan.call(&mut Counter(&mut Vec::new()), args).unwrap();
    assert_eq!(result.as_slice(), &[3, 3, 1]);
}
