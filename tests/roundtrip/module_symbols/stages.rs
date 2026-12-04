use kirin::ir::{ModuleSymbolError, ModuleSymbolRef};
use kirin::prelude::*;
use kirin_test_languages::{GraphFunctionLanguage, ModuleSymbolLanguage};

#[derive(Debug, StageMeta, ParseDispatch, RenderDispatch)]
enum Stages {
    #[stage(name = "architecture")]
    Architecture(StageInfo<ModuleSymbolLanguage>),
    #[stage(name = "qec")]
    Qec(StageInfo<GraphFunctionLanguage>),
}

#[test]
fn explicit_lookup_works_in_a_program_with_different_stage_dialects() {
    let mut program = Program::<Stages>::new();
    program
        .parse("stage @qec mod @consumer {} stage @architecture mod @uarch { zone @gate; }")
        .unwrap();
    let architecture = program.stage_by_name("architecture").unwrap();
    let qec = program.stage_by_name("qec").unwrap();
    let reference = ModuleSymbolRef::qualified("uarch", "gate");
    let target = program
        .resolve_module_symbol::<ModuleSymbolLanguage>(architecture, &reference)
        .unwrap();
    assert_eq!(
        program.resolve_module_symbol::<ModuleSymbolLanguage>(qec, &reference),
        Err(ModuleSymbolError::UnavailableStage(qec))
    );
    assert_eq!(
        program.resolve_module_symbol::<GraphFunctionLanguage>(architecture, &reference),
        Err(ModuleSymbolError::UnavailableStage(architecture))
    );
    let Stages::Architecture(stage) = program.stage(architecture).unwrap() else {
        panic!("wrong stage")
    };
    assert!(matches!(
        target.definition(stage),
        ModuleSymbolLanguage::Zone { .. }
    ));
}
