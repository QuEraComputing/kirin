//! The field type controls storage. Delegation still targets the inner dialect.
use kirin::ir::{BranchOp, HasArgumentsMut, HasResultsMut, TestSSAValue, TryProjectTo};
use kirin::prelude::*;
use kirin_arith::{Arith, ArithType, interpreter::DivisionByZero};
use kirin_cf::ControlFlow;
use kirin_function::Lexical;
use kirin_interpreter::{
    ConcreteInterpreter, Interpretable, InterpreterError, SameStageLinker, expect_single,
};
use kirin_test_utils::roundtrip;

#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint, Interpretable)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[kirin(type = ArithType, builders)]
#[wraps]
enum Language {
    Function(Lexical<ArithType>),
    Cf(Box<ControlFlow<ArithType>>),
    Math {
        op: ::std::boxed::Box<Arith<ArithType>>,
    },
}

#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[kirin(type = ArithType)]
#[wraps(lift_project_from(Arith<ArithType>))]
struct Outer {
    inner: Box<Language>,
}

#[test]
fn boxed_lift_and_projection_preserve_values() {
    let lhs = SSAValue::from(TestSSAValue(1));
    let rhs = SSAValue::from(TestSSAValue(2));
    let result = ResultValue::from(TestSSAValue(3));
    let add = Arith::Add { lhs, rhs, result };
    let mut op = Outer::from(add.clone());
    assert!(op.is_pure());
    assert_eq!(op.arguments().copied().collect::<Vec<_>>(), [lhs, rhs]);
    assert_eq!(op.results().next(), Some(&result));
    *op.arguments_mut().next().unwrap() = rhs;
    *op.results_mut().next().unwrap() = ResultValue::from(TestSSAValue(4));
    let projected: Arith<ArithType> = op.try_project_to().unwrap();
    assert_eq!(
        projected.arguments().copied().collect::<Vec<_>>(),
        [rhs, rhs]
    );
    assert_eq!(
        projected.results().next(),
        Some(&ResultValue::from(TestSSAValue(4)))
    );
    let Language::Math { op } = Language::from(add.clone()) else {
        panic!()
    };
    assert_eq!(*op, add);
}

#[test]
fn boxed_named_fields_roundtrip() {
    let args = &[("x", ArithType::I64), ("y", ArithType::I64)];
    roundtrip::assert_statement_roundtrip::<Outer>("%r = add %x, %y -> i64", args);
}

#[test]
fn boxed_branches_execute_and_roundtrip() {
    #[derive(Debug)]
    struct Failure;
    impl From<InterpreterError> for Failure {
        fn from(_: InterpreterError) -> Self {
            Self
        }
    }
    impl From<DivisionByZero> for Failure {
        fn from(_: DivisionByZero) -> Self {
            Self
        }
    }

    let text = r#"
stage @test fn @main(i64, i64) -> i64;
specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    %r = add %x, %y -> i64;
    br ^exit(%r);
  }
  ^exit(%z: i64) { ret %z; }
}
"#;
    roundtrip::assert_program_roundtrip::<Language>(text);
    let mut program = Program::<StageInfo<Language>>::new();
    program.parse(text).unwrap();
    let stage = program
        .stage(program.stage_by_name("test").unwrap())
        .unwrap();
    verify_derived(stage).unwrap();
    let mut branch = stage
        .statement_arena()
        .iter()
        .map(|item| item.definition())
        .find(|op| matches!(op, Language::Cf(_)))
        .unwrap()
        .clone();
    assert!(branch.is_terminator());
    assert_eq!(branch.successor_operands(0).unwrap().len(), 1);
    let replacement = SSAValue::from(TestSSAValue(99));
    *branch.arguments_mut().next().unwrap() = replacement;
    assert_eq!(branch.successor_operands(0), Some([replacement].as_slice()));
    let wrong_variant: Result<Arith<ArithType>, _> = branch.clone().try_project_to();
    assert!(wrong_variant.is_err());
    let projected: ControlFlow<ArithType> = branch.try_project_to().unwrap();
    assert_eq!(projected.arguments().next(), Some(&replacement));

    let mut interp = ConcreteInterpreter::<_, i64, Failure, SameStageLinker>::new(&program);
    let values = interp.call_by_name("test", "main", [3, 5]).unwrap();
    assert_eq!(expect_single::<_, Failure>(values).unwrap(), 8);
}
