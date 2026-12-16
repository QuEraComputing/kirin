//! `SparseForwardInterp::conservative_fallback` under constant propagation.

use kirin::prelude::*;
use kirin_arith::{Arith, ArithType};
use kirin_cf::ControlFlow;
use kirin_constprop::{ConstProp, ConstPropValue};
use kirin_function::Lexical;
use kirin_interpreter::{
    AbstractInterpreter, ForwardEval, Interpretable, InterpreterError, SparseForwardInterp,
    expect_single,
};

/// Functions whose arithmetic and branches have no modeled semantics.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = ArithType)]
enum UnmodeledLanguage {
    #[wraps]
    Lexical(Lexical<ArithType>),
    #[wraps]
    Arith(Arith<ArithType>),
    #[wraps]
    ControlFlow(ControlFlow<ArithType>),
}

impl<I> Interpretable<I, ForwardEval> for UnmodeledLanguage
where
    I: SparseForwardInterp + AbstractInterpreter,
    I::Value: HasTop + HasBottom + PartialEq,
    Lexical<ArithType>: Interpretable<I, ForwardEval>,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        match self {
            Self::Lexical(statement) => statement.interpret(interp),
            Self::Arith(statement) => interp.conservative_fallback(statement),
            Self::ControlFlow(statement) => interp.conservative_fallback(statement),
        }
    }
}

fn parse(source: &str) -> Program<StageInfo<UnmodeledLanguage>> {
    let mut program = Program::new();
    ParseProgramText::parse(&mut program, source).unwrap();
    program
}

fn analyze(
    program: &Program<StageInfo<UnmodeledLanguage>>,
    args: [ConstPropValue<i64>; 2],
) -> Result<ConstPropValue<i64>, InterpreterError> {
    let analyzed =
        ConstProp::<_, i64, InterpreterError>::new(program).analyze_by_name("test", "f", args)?;
    expect_single(analyzed.response(analyzed.root()).unwrap())
}

#[test]
fn results_are_top_unless_an_operand_is_bottom() {
    let program = parse(
        r#"
stage @test fn @f(i64, i64) -> i64;
specialize @test fn @f(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    %sum = add %x, %y -> i64;
    ret %sum;
  }
}
"#,
    );
    let known = [ConstPropValue::Const(2), ConstPropValue::Const(3)];
    assert_eq!(analyze(&program, known), Ok(ConstPropValue::Top));
    let unreached = [ConstPropValue::Bottom, ConstPropValue::Const(3)];
    assert_eq!(analyze(&program, unreached), Ok(ConstPropValue::Bottom));
}

#[test]
fn terminators_are_rejected() {
    let program = parse(
        r#"
stage @test fn @f(i64, i64) -> i64;
specialize @test fn @f(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    br ^exit(%x);
  }
  ^exit(%z: i64) {
    ret %z;
  }
}
"#,
    );
    let args = [ConstPropValue::Const(2), ConstPropValue::Const(3)];
    assert!(matches!(
        analyze(&program, args),
        Err(InterpreterError::UnsupportedFallback(_))
    ));
}
