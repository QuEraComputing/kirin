//! A compiler can supply borrowed state for another crate's dialect.
//! Calls use the ordinary call boundary, including when a rule suspends twice.
use kirin::prelude::*;
use kirin_arith::Arith;
use kirin_function::{Call, CallLike};
use kirin_interpreter::{ConcreteInterpreter, ConcreteRules, ConcreteStep, InterpreterError};
use kirin_test_languages::GraphFunctionLanguage as Op;

#[path = "concrete_rules/resume.rs"]
mod resume;
#[path = "concrete_rules/stages.rs"]
mod stages;

type Step = ConcreteStep<i64, Option<Symbol>>;

struct Counter<'a>(&'a mut Vec<i64>);

impl ConcreteRules<Op, Option<Symbol>> for Counter<'_> {
    type Value = i64;
    type Error = InterpreterError;

    fn evaluate(&mut self, op: &Op, args: Product<i64>) -> Result<Step, InterpreterError> {
        match op {
            Op::Arith(Arith::Add { .. }) => {
                let sum = args[0] + args[1];
                self.0.push(sum);
                Ok(Step::Values(Product::from_vec(vec![sum])))
            }
            Op::Return(_) => Ok(Step::Return(args)),
            Op::Call(Call::Named(call)) => Ok(Step::Call {
                symbol: call.target(),
                args,
                continuation: Some(call.target()),
            }),
            _ => Err(InterpreterError::Custom("unhandled operation")),
        }
    }

    fn resume(
        &mut self,
        next: Option<Symbol>,
        args: Product<i64>,
    ) -> Result<Step, InterpreterError> {
        match next {
            Some(symbol) => Ok(Step::Call {
                symbol,
                args,
                continuation: None,
            }),
            None => Ok(Step::Values(args)),
        }
    }
}

const TWICE: &str = r#"
stage @test fn @double(i64) -> i64;
stage @test fn @main(i64) -> i64;

specialize @test fn @double(i64) -> i64 digraph ^g0(%x: i64) {
  %y = add %x, %x -> i64;
  yield %y;
}

specialize @test fn @main(i64) -> i64 block ^body(%x: i64) {
  %v = call.named @double(%x) -> i64;
  %r = add %x, %v -> i64;
  ret %r;
}
"#;

#[test]
fn borrowed_state_spans_fresh_graph_activations_and_block_returns() {
    let mut program = Program::<StageInfo<Op>>::new();
    ParseProgramText::parse(&mut program, TWICE).unwrap();
    let mut trace = vec![];
    let mut counter = Counter(&mut trace);
    let mut engine = ConcreteInterpreter::new(&program).with_rules(&mut counter);
    assert_eq!(
        engine.call_by_name("test", "main", [3]).unwrap().as_slice(),
        &[15]
    );
    assert_eq!(
        engine.call_by_name("test", "main", [5]).unwrap().as_slice(),
        &[25]
    );
    assert_eq!(trace, [6, 12, 15, 10, 20, 25]);
}

#[test]
fn operand_only_rules_still_check_result_arity() {
    struct MissingResult;
    impl ConcreteRules<Op> for MissingResult {
        type Value = i64;
        type Error = InterpreterError;

        fn evaluate(
            &mut self,
            _: &Op,
            _: Product<i64>,
        ) -> Result<ConcreteStep<i64>, InterpreterError> {
            Ok(ConcreteStep::Values(Product::new()))
        }
    }
    let mut program = Program::<StageInfo<Op>>::new();
    ParseProgramText::parse(&mut program, TWICE).unwrap();
    let error = ConcreteInterpreter::new(&program)
        .with_rules(&mut MissingResult)
        .call_by_name("test", "double", [0])
        .unwrap_err();
    assert!(matches!(
        error,
        InterpreterError::ProductArityMismatch {
            expected: 1,
            actual: 0
        }
    ));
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
}

#[test]
#[ignore = "timing probe, run with --release -- --ignored --nocapture"]
fn time_two_graph_activations_per_block_call() {
    use std::{hint::black_box, time::Instant};

    let mut program = Program::<StageInfo<Op>>::new();
    ParseProgramText::parse(&mut program, TWICE).unwrap();
    let mut trace = Vec::new();
    let run = |trace: &mut Vec<i64>| {
        trace.clear();
        ConcreteInterpreter::new(&program)
            .with_rules(&mut Counter(trace))
            .call_by_name("test", "main", [black_box(3)])
            .unwrap()
    };
    assert_eq!(run(&mut trace).as_slice(), &[15]);
    let start = Instant::now();
    for _ in 0..100_000 {
        black_box(run(&mut trace));
    }
    eprintln!("{:?} per call", start.elapsed() / 100_000);
}

#[test]
fn resolved_targets_follow_the_stage_across_root_calls() {
    // The local name resolves to a different body in the second stage.
    let other = TWICE
        .replace("@test", "@other")
        .replace("yield %y;", "yield %x;");
    let mut program = Program::<StageInfo<Op>>::new();
    ParseProgramText::parse(&mut program, &format!("{TWICE}\n{other}")).unwrap();
    let mut trace = vec![];
    let mut counter = Counter(&mut trace);
    let mut engine = ConcreteInterpreter::new(&program).with_rules(&mut counter);
    for (stage, expected) in [("test", 15), ("other", 6), ("test", 15)] {
        let result = engine.call_by_name(stage, "main", [3]).unwrap();
        assert_eq!(result.as_slice(), &[expected]);
    }
}
