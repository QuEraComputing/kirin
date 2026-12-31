//! A value domain that implements only some `MathValue` operations: the rest
//! use the default `None` and fail with `MathTypeMismatch` in the interpreter.
use kirin::prelude::*;
use kirin_function::{Function, Return};
use kirin_interpreter::{ConcreteInterpreter, Interpretable, InterpreterError, expect_single};
use kirin_math::{Math, MathValue, interpreter::MathTypeMismatch};
use kirin_test_languages::SimpleType;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint, Interpretable)]
#[wraps]
#[kirin(type = SimpleType)]
enum IntMathLanguage {
    Function(Function<SimpleType>),
    Math(Math<SimpleType>),
    Return(Return<SimpleType>),
}

/// Integers support the operations that keep them integers.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Int(i64);

impl From<bool> for Int {
    fn from(value: bool) -> Self {
        Int(value.into())
    }
}

impl MathValue for Int {
    type Bool = bool;

    fn fabs(self) -> Option<Self> {
        self.0.checked_abs().map(Int)
    }

    fn copysign(self, y: Self) -> Option<Self> {
        let magnitude = self.0.checked_abs()?;
        Some(Int(if y.0 < 0 { -magnitude } else { magnitude }))
    }

    fn pow(self, y: Self) -> Option<Self> {
        self.0.checked_pow(y.0.try_into().ok()?).map(Int)
    }
}

fn run(expr: &str, args: &[i64]) -> Result<Int, InterpreterError> {
    let (params, inputs) = match args.len() {
        1 => ("i64".to_owned(), "%x: i64".to_owned()),
        2 => ("i64, i64".to_owned(), "%x: i64, %y: i64".to_owned()),
        _ => panic!("expected unary or binary operation"),
    };
    let mut program = Program::<StageInfo<IntMathLanguage>>::new();
    program
        .parse(&format!(
            r#"
stage @test fn @main({params}) -> i64;
specialize @test fn @main({params}) -> i64 cfg {{
    ^entry({inputs}) {{
        %out = {expr} -> i64;
        ret %out;
    }}
}}
"#
        ))
        .unwrap();
    ConcreteInterpreter::<_, Int, InterpreterError>::new(&program)
        .call_by_name("test", "main", args.iter().copied().map(Int))
        .and_then(expect_single)
}

#[test]
fn implemented_operations_evaluate() {
    assert_eq!(run("fabs %x", &[-3]), Ok(Int(3)));
    assert_eq!(run("copysign %x, %y", &[3, -1]), Ok(Int(-3)));
    assert_eq!(run("pow %x, %y", &[2, 3]), Ok(Int(8)));
}

#[test]
fn unimplemented_operations_are_type_mismatches() {
    let mismatch = Err(InterpreterError::from(MathTypeMismatch));
    for expr in ["sqrt %x", "sin %x", "isnan %x", "ulp %x"] {
        assert_eq!(run(expr, &[4]), mismatch, "{expr}");
    }
    for expr in ["atan2 %x, %y", "log %x, %y", "fmod %x, %y"] {
        assert_eq!(run(expr, &[4, 2]), mismatch, "{expr}");
    }
    // An implemented operation reports `None` for operands it rejects.
    assert_eq!(run("pow %x, %y", &[2, -1]), mismatch);
}
