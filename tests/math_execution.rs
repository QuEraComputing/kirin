use kirin::prelude::*;
use kirin_arith::{Arith, ArithType, ArithValue};
use kirin_constant::Constant;
use kirin_function::{Function, Return};
use kirin_interpreter::{ConcreteInterpreter, Interpretable, InterpreterError};
use kirin_math::{Math, constants};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint, Interpretable)]
#[wraps]
#[kirin(type = ArithType)]
enum Language {
    Function(Function<ArithType>),
    Constant(Constant<ArithValue, ArithType>),
    Arith(Arith<ArithType>),
    Math(Math<ArithType>),
    Return(Return<ArithType>),
}

#[test]
fn executes_constant_arithmetic_and_math_together() {
    let mut program = Program::<StageInfo<Language>>::new();
    for pi in [
        ArithValue::F32(constants::f32::PI),
        ArithValue::F64(constants::f64::PI),
    ] {
        let ty = pi.type_of();
        program
            .parse(&format!(
                r#"
stage @test_{ty} fn @main_{ty}({ty}) -> {ty};
specialize @test_{ty} fn @main_{ty}({ty}) -> {ty} cfg {{
    ^entry(%x: {ty}) {{
        %pi = constant {pi} -> {ty};
        %angle = mul %x, %pi -> {ty};
        %out = sin %angle -> {ty};
        ret %out;
    }}
}}
"#
            ))
            .unwrap();
    }

    for (x, expected) in [(0.5, 1.0), (1.5, -1.0)] {
        let single: Result<Product<f32>, InterpreterError> =
            ConcreteInterpreter::new(&program).call_by_name("test_f32", "main_f32", [x as f32]);
        let double: Result<Product<f64>, InterpreterError> =
            ConcreteInterpreter::new(&program).call_by_name("test_f64", "main_f64", [x]);
        assert!((single.unwrap().as_slice()[0] - expected as f32).abs() < 1e-6);
        assert!((double.unwrap().as_slice()[0] - expected).abs() < 1e-12);
    }
}
