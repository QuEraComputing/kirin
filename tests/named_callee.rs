//! A named call resolves its symbol in the lookup stage before choosing a target.
use kirin::prelude::*;
use kirin_interpreter::{Callee, CrossStageLinker, InterpreterError, Linker, SameStageLinker};
use kirin_test_languages::GraphFunctionLanguage;

type Stage = StageInfo<GraphFunctionLanguage>;

#[test]
fn missing_local_symbol_and_missing_function_remain_distinct() {
    let mut program = Program::<Stage>::new();
    let stage = program.add_stage().stage(Stage::default()).new();
    let missing = Symbol::from(usize::MAX);
    let unknown = program
        .stage_mut(stage)
        .unwrap()
        .symbol_table_mut()
        .intern("unknown".into());
    assert!(matches!(
        SameStageLinker.resolve(&program, stage, &Callee::Named(missing)),
        Err(InterpreterError::MissingCallSymbol(s)) if s == missing
    ));
    assert!(matches!(
        SameStageLinker.resolve(&program, stage, &Callee::Named(unknown)),
        Err(InterpreterError::MissingFunctionName(name)) if name == "unknown"
    ));
}

#[test]
fn cross_stage_calls_use_the_callers_name() {
    let mut program = Program::<Stage>::new();
    ParseProgramText::parse(
        &mut program,
        r#"
stage @target fn @double(i64) -> i64;
specialize @target fn @double(i64) -> i64 block ^body(%x: i64) {
  %y = add %x, %x -> i64;
  ret %y;
}
"#,
    )
    .unwrap();
    let target = program.stage_by_name("target").unwrap();
    let caller = program.add_stage().stage(Stage::default()).new();
    let symbols = program.stage_mut(caller).unwrap().symbol_table_mut();
    symbols.intern("padding".into());
    let symbol = symbols.intern("double".into());
    assert_ne!(
        program
            .stage(target)
            .unwrap()
            .symbol_table()
            .lookup("double"),
        Some(symbol)
    );
    let linked = CrossStageLinker
        .resolve(&program, caller, &Callee::Named(symbol))
        .unwrap();
    assert_eq!(linked.stage, target);
}
