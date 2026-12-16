use kirin::ir::{
    HasModuleSymbols, ModuleSymbolRef,
    walk::{PreOrder, WalkOrder, WalkResult},
};
use kirin::parsers::ParseModuleText;
use kirin::prelude::*;
use kirin_test_languages::ModuleSymbolLanguage as Lang;

#[test]
fn cross_stage_paths_survive_program_text_with_named_resolution_context() {
    let mut program = Program::<StageInfo<Lang>>::new();
    program.parse("stage @qec mod @gadgets { use_zone @uarch::@gate; } stage @architecture mod @uarch { zone @gate; }").unwrap();
    let text = program.sprint();
    assert!(text.contains("@uarch::@gate"));
    let mut restored = Program::<StageInfo<Lang>>::new();
    restored.parse(&text).unwrap();
    for program in [&program, &restored] {
        let qec_id = program.stage_by_name("qec").unwrap();
        let qec = program.stage(qec_id).unwrap();
        let gadgets = program.resolve_module::<Lang>("gadgets", qec_id).unwrap();
        let consumer = gadgets.members(qec).next().unwrap();
        let Lang::UseZone { target: reference } = consumer.definition(qec) else {
            panic!("expected a zone reference");
        };
        assert_eq!(reference, &ModuleSymbolRef::qualified("uarch", "gate"));

        // The compiler supplies its explicit architecture-stage context by name.
        let architecture = program.stage_by_name("architecture").unwrap();
        let target = program
            .resolve_module_symbol::<Lang>(architecture, reference)
            .unwrap();
        assert!(matches!(
            target.definition(program.stage(architecture).unwrap()),
            Lang::Zone { .. }
        ));
    }
}

#[test]
fn references_inside_callable_bodies_are_enumerable() {
    let mut program = Program::<StageInfo<Lang>>::new();
    program.parse("stage @qec fn @prepare() -> i64; specialize @qec fn @prepare() -> i64 cfg { ^entry() { use_zone @uarch::@gate; %v = constant 1 -> i64; ret %v; } } stage @architecture mod @uarch { zone @gate; }").unwrap();
    let printed = program.sprint();
    let mut restored = Program::<StageInfo<Lang>>::new();
    restored.parse(&printed).unwrap();
    for program in [&program, &restored] {
        let qec = program.stage_by_name("qec").unwrap();
        let stage = program.stage(qec).unwrap();
        let function = program.resolve_staged_function("prepare", qec).unwrap();
        let specialization = function
            .expect_info(stage)
            .unique_live_specialization()
            .unwrap();
        let definition = *specialization.expect_info(stage).definition();
        let mut refs = Vec::new();
        PreOrder::walk(stage, definition, |stage, stmt| {
            stmt.definition(stage)
                .visit_module_symbol_refs(&mut |r| refs.push(r.clone()));
            WalkResult::Advance
        });
        assert_eq!(refs, [ModuleSymbolRef::qualified("uarch", "gate")]);
    }
}

#[test]
fn reference_enumeration_after_retry_visits_only_attached_module_members() {
    let mut stage = StageInfo::<Lang>::default();
    let error = ParseModuleText::parse_module(
        &mut stage,
        (),
        "mod @uarch { use_zone @uarch::@abandoned; zone @gate; code @gate; }",
    )
    .unwrap_err();
    assert!(error.to_string().contains("duplicate module symbol @gate"));

    let module = ParseModuleText::parse_module(
        &mut stage,
        (),
        "mod @uarch { use_zone @uarch::@gate; zone @gate; }",
    )
    .unwrap();
    let mut refs = Vec::new();
    for member in module.members(&stage) {
        PreOrder::walk(&stage, member, |stage, stmt| {
            stmt.definition(stage)
                .visit_module_symbol_refs(&mut |reference| refs.push(reference.clone()));
            WalkResult::Advance
        });
    }
    assert_eq!(refs, [ModuleSymbolRef::qualified("uarch", "gate")]);
    let target = stage.resolve_module_symbol(&refs[0], None).unwrap();
    assert_eq!(target, module.members(&stage).nth(1).unwrap());
}

#[test]
fn standalone_reference_resolves_after_its_stage_joins_a_program() {
    let mut source = StageInfo::<Lang>::default();
    let module = ParseModuleText::parse_module(
        &mut source,
        (),
        "mod @uarch { zone @gate; use_zone @uarch::@gate; }",
    )
    .unwrap();
    let printed = module.render(&source).into_string().unwrap();
    assert!(printed.contains("mod @uarch"));
    assert!(printed.contains("use_zone @uarch::@gate"));

    let mut program = Program::<StageInfo<Lang>>::new();
    let target_stage = program.add_stage().stage(StageInfo::default()).new();
    let unrelated = program
        .parse_module(target_stage, "mod @hardware { zone @memory; }")
        .unwrap();
    let target = program
        .parse_module(target_stage, "mod @uarch { zone @gate; }")
        .unwrap();
    let source_stage = program.add_stage().stage(source).new();

    let source = program.stage(source_stage).unwrap();
    let destination = program.stage(target_stage).unwrap();
    assert_eq!(
        source.symbol_table().lookup("uarch"),
        destination.symbol_table().lookup("hardware"),
    );
    assert_eq!(
        source.symbol_table().lookup("gate"),
        destination.symbol_table().lookup("memory"),
    );
    let consumer = module.members(source).nth(1).unwrap();
    let Lang::UseZone { target: reference } = consumer.definition(source) else {
        panic!("expected a zone reference");
    };
    let resolved = program
        .resolve_module_symbol::<Lang>(target_stage, reference)
        .unwrap();
    assert_eq!(resolved, target.members(destination).next().unwrap());
    assert_ne!(resolved, unrelated.members(destination).next().unwrap());
}
