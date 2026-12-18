//! Differential checks for prepared and ordinary concrete rules.
use super::*;
use kirin_interpreter::{Callee, PreparedRules};

pub(super) fn prepare(program: &Program<StageInfo<Op>>) -> PreparedRules<'_, Op> {
    let stage = program.stage_by_name("test").unwrap();
    let entry = program.resolve_staged_function("main", stage).unwrap();
    PreparedRules::new(program, stage, Callee::Staged(entry)).unwrap()
}

#[test]
fn deep_calls_suspend_on_the_driver_stack() {
    struct Countdown;
    impl ConcreteRules<Op, ()> for Countdown {
        type Value = i64;
        type Error = InterpreterError;

        fn evaluate(
            &mut self,
            op: &Op,
            args: Product<i64>,
        ) -> Result<ConcreteStep<i64, ()>, InterpreterError> {
            match op {
                Op::Call(Call::Named(c)) if args[0] > 0 => Ok(ConcreteStep::Call {
                    symbol: c.target(),
                    args: [args[0] - 1].into_iter().collect(),
                    continuation: (),
                }),
                Op::Call(_) => Ok(ConcreteStep::Values(args)),
                Op::Return(_) => Ok(ConcreteStep::Return(args)),
                _ => Err(InterpreterError::Custom("unexpected operation")),
            }
        }
    }

    let mut program = Program::<StageInfo<Op>>::new();
    ParseProgramText::parse(
        &mut program,
        r#"
stage @test fn @main(i64) -> i64;

specialize @test fn @main(i64) -> i64 block ^body(%x: i64) {
  %v = call.named @main(%x) -> i64;
  ret %v;
}
"#,
    )
    .unwrap();
    let result = ConcreteInterpreter::new(&program)
        .with_rules(&mut Countdown)
        .call_by_name("test", "main", [4_096])
        .unwrap();
    assert_eq!(result.as_slice(), &[0]);
    let result = prepare(&program)
        .call(&mut Countdown, Product::from_vec(vec![4_096]))
        .unwrap();
    assert_eq!(result.as_slice(), &[0]);
}

#[test]
fn repeated_calls_have_fresh_bindings_even_after_an_error() {
    let mut program = Program::<StageInfo<Op>>::new();
    program.parse(TWICE).unwrap();
    let plan = prepare(&program);
    let mut trace = Vec::new();
    let mut counter = Counter(&mut trace);
    for (input, expected) in [(3, 15), (5, 25)] {
        assert!(matches!(
            plan.call(&mut counter, Product::new()),
            Err(InterpreterError::BlockArityMismatch {
                expected: 1,
                actual: 0,
                ..
            })
        ));
        let result = plan
            .call(&mut counter, Product::from_vec(vec![input]))
            .unwrap();
        assert_eq!(result.as_slice(), &[expected]);
    }
    assert_eq!(trace, [6, 12, 15, 10, 20, 25]);
}

#[test]
fn unresolved_named_callee_fails_only_when_called() {
    let mut program = Program::<StageInfo<Op>>::new();
    let text = TWICE.replace(
        "specialize @test fn @double",
        "stage @other fn @double(i64) -> i64;\nspecialize @other fn @double",
    );
    program.parse(&text).unwrap();
    let plan = prepare(&program);
    let mut trace = Vec::new();
    let mut counter = Counter(&mut trace);
    let error = plan
        .call(&mut counter, Product::from_vec(vec![1]))
        .unwrap_err();
    let ordinary = ConcreteInterpreter::new(&program)
        .with_rules(&mut counter)
        .call_by_name("test", "main", [1])
        .unwrap_err();
    assert_eq!(error, ordinary);
    assert!(trace.is_empty());
}
