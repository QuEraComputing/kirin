//! Constant propagation through a language that includes `Array`.

use kirin::prelude::*;
use kirin_constprop::{ConstProp, ConstPropValue};
use kirin_interpreter::{InterpreterError, expect_single};
use kirin_test_languages::ConstPropArrayLanguage;

/// The fact returned by `@f`, which picks one of three elements.
fn analyze(args: [ConstPropValue<i64>; 2]) -> ConstPropValue<i64> {
    let mut program: Program<StageInfo<ConstPropArrayLanguage>> = Program::new();
    ParseProgramText::parse(
        &mut program,
        r#"
stage @test fn @f(i64, i64) -> i64;
specialize @test fn @f(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %i: i64) {
    %array = array.from_elements [%x, %x, %x] -> array<3xi64>;
    %picked = array.extract %array[%i] -> i64;
    ret %picked;
  }
}
"#,
    )
    .unwrap();
    let analyzed = ConstProp::<_, i64, InterpreterError>::new(&program)
        .analyze_by_name("test", "f", args)
        .unwrap();
    expect_single::<_, InterpreterError>(analyzed.response(analyzed.root()).unwrap()).unwrap()
}

#[test]
fn array_results_are_top_unless_an_operand_is_bottom() {
    use ConstPropValue::{Bottom, Const, Top};

    assert_eq!(analyze([Const(7), Const(1)]), Top);
    assert_eq!(analyze([Top, Const(1)]), Top);
    // `Bottom` passes through both operations, or enters at the second one.
    assert_eq!(analyze([Bottom, Const(1)]), Bottom);
    assert_eq!(analyze([Const(7), Bottom]), Bottom);
}
