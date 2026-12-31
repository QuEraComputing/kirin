//! The field type controls storage. Delegation still targets the inner dialect.
use kirin::ir::{
    BranchStatement, HasArgumentsMut, HasResultsMut, LiftProject, TestSSAValue, TryProjectTo,
};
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

/// Boxing the larger payload is what shrinks the enum.
#[test]
fn boxing_the_large_payload_shrinks_the_enum() {
    #[derive(Clone, Debug, PartialEq, Dialect)]
    #[kirin(type = ArithType)]
    struct Pair {
        lhs: SSAValue,
        rhs: SSAValue,
        // IR ids are four bytes, so pad the payload until it clearly
        // outweighs a `Box` pointer.
        carry: SSAValue,
        scale: SSAValue,
        offset: SSAValue,
        mask: SSAValue,
        result: ResultValue,
    }

    #[derive(Clone, Debug, PartialEq, Dialect)]
    #[kirin(type = ArithType)]
    struct Single {
        arg: SSAValue,
    }

    #[derive(Clone, Debug, PartialEq, Dialect)]
    #[kirin(type = ArithType)]
    #[wraps]
    enum Inline {
        Add(Pair),
        Neg(Single),
    }

    #[derive(Clone, Debug, PartialEq, Dialect)]
    #[kirin(type = ArithType)]
    #[wraps]
    enum Boxed {
        Add(Box<Pair>),
        Neg(Single),
    }

    use std::mem::size_of;
    assert!(size_of::<Boxed>() < size_of::<Inline>());
    let lhs = SSAValue::from(TestSSAValue(1));
    let pair = Pair {
        lhs,
        rhs: lhs,
        carry: lhs,
        scale: lhs,
        offset: lhs,
        mask: lhs,
        result: ResultValue::from(TestSSAValue(2)),
    };
    assert_eq!(
        Boxed::from(pair.clone()).arguments().count(),
        Inline::from(pair).arguments().count()
    );
}

/// `LiftProject` without `#[wraps]` treats a boxed field like `#[wraps]` does.
#[test]
fn lift_project_without_wraps_unboxes() {
    #[derive(Debug, LiftProject)]
    #[kirin(type = ArithType)]
    enum Lifted {
        Math(Box<Arith<ArithType>>),
        Cf {
            op: ::std::boxed::Box<ControlFlow<ArithType>>,
        },
    }

    let add = Arith::Add {
        lhs: SSAValue::from(TestSSAValue(1)),
        rhs: SSAValue::from(TestSSAValue(2)),
        result: ResultValue::from(TestSSAValue(3)),
    };
    let lifted = Lifted::from(add.clone());
    let projected: Arith<ArithType> = lifted.try_project_to().unwrap();
    assert_eq!(projected, add);
    let wrong: Result<ControlFlow<ArithType>, _> = Lifted::from(add).try_project_to();
    assert!(wrong.is_err());
}
