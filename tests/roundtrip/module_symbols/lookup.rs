use kirin::ir::{HasModuleSymbols, ModuleSymbolError, ModuleSymbolRef};
use kirin::parsers::ParseModuleText;
use kirin::prelude::*;
use kirin_test_languages::ModuleSymbolLanguage as Lang;

#[test]
fn explicit_stage_resolves_same_spelling_without_function_registration() {
    let mut program = Program::<StageInfo<Lang>>::new();
    let architecture = program
        .add_stage()
        .stage(StageInfo::default())
        .name("architecture")
        .new();
    let qec = program
        .add_stage()
        .stage(StageInfo::default())
        .name("qec")
        .new();
    // The same spelling gets different stage-local IDs in the two stages.
    program
        .stage_mut(qec)
        .unwrap()
        .with_builder(|b| {
            b.symbol_table_mut().intern("padding".into());
        })
        .expect("the session builds valid IR");
    let architecture_module = program
        .parse_module(architecture, "mod @uarch { zone @gate; }")
        .unwrap();
    program
        .parse_module(qec, "mod @uarch { code @gate; use_zone @uarch::@gate; }")
        .unwrap();
    let consumer = program.resolve_module::<Lang>("uarch", qec).unwrap();
    // Module IDs can coincide across stages. Program lookup requires the path.
    assert_eq!(architecture_module, consumer);
    assert_eq!(
        program.resolve_module_symbol::<Lang>(architecture, &ModuleSymbolRef::local("gate")),
        Err(ModuleSymbolError::QualifiedReferenceRequired)
    );
    let use_stmt = consumer
        .members(program.stage(qec).unwrap())
        .nth(1)
        .unwrap();
    let mut references = Vec::new();
    use_stmt
        .definition(program.stage(qec).unwrap())
        .visit_module_symbol_refs(&mut |r| references.push(r.clone()));
    assert_eq!(references, [ModuleSymbolRef::qualified("uarch", "gate")]);
    let target = program
        .resolve_module_symbol::<Lang>(architecture, &references[0])
        .unwrap();
    assert!(matches!(
        target.definition(program.stage(architecture).unwrap()),
        Lang::Zone { .. }
    ));
    let other = program
        .resolve_module_symbol::<Lang>(qec, &references[0])
        .unwrap();
    assert!(matches!(
        other.definition(program.stage(qec).unwrap()),
        Lang::Code { .. }
    ));
    assert!(program.lookup_function_by_name("gate").is_none());
}

#[test]
fn resolution_errors_and_local_scope_are_explicit() {
    let mut program = Program::<StageInfo<Lang>>::new();
    let stage = program.add_stage().stage(StageInfo::default()).new();
    let module = program
        .parse_module(stage, "mod @a { use_zone @gate; zone @gate; }")
        .unwrap();
    let reference = ModuleSymbolRef::local("gate");
    let info = program.stage(stage).unwrap();
    assert_eq!(
        program.resolve_module_symbol::<Lang>(stage, &reference),
        Err(ModuleSymbolError::QualifiedReferenceRequired)
    );
    assert_eq!(
        info.resolve_module_symbol(&reference, None),
        Err(ModuleSymbolError::MissingLocalModule)
    );
    let use_site = module.members(info).next().unwrap();
    let Lang::UseZone { target: reference } = use_site.definition(info) else {
        panic!("expected a zone reference");
    };
    assert_eq!(reference, &ModuleSymbolRef::local("gate"));
    let target = info.resolve_module_symbol(reference, Some(module)).unwrap();
    assert_eq!(target, module.members(info).nth(1).unwrap());
    assert_eq!(
        program.resolve_module_symbol::<Lang>(stage, &ModuleSymbolRef::qualified("absent", "gate")),
        Err(ModuleSymbolError::MissingModule("absent".into()))
    );
    let error = program
        .resolve_module_symbol::<Lang>(stage, &ModuleSymbolRef::qualified("a", "absent"))
        .unwrap_err();
    assert_eq!(
        error,
        ModuleSymbolError::MissingSymbol {
            name: "absent".into(),
            module,
            module_name: Some("a".into()),
        }
    );
    assert_eq!(
        error.to_string(),
        "module symbol @absent does not exist in module @a"
    );
    let local = ModuleSymbolRef::local("absent");
    assert_eq!(info.resolve_module_symbol(&local, Some(module)), Err(error));

    let anonymous = program.parse_module(stage, "mod {}").unwrap();
    let error = program
        .stage(stage)
        .unwrap()
        .resolve_module_symbol(&local, Some(anonymous))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("module symbol @absent does not exist in {anonymous:?}")
    );
    let mut other = Program::<StageInfo<Lang>>::new();
    other.add_stage().stage(StageInfo::default()).new();
    let unavailable = other.add_stage().stage(StageInfo::default()).new();
    assert_eq!(
        program
            .resolve_module_symbol::<Lang>(unavailable, &ModuleSymbolRef::qualified("a", "gate")),
        Err(ModuleSymbolError::UnavailableStage(unavailable))
    );
}

#[test]
fn bare_reference_resolves_from_inside_a_module_function() {
    let mut program = Program::<StageInfo<Lang>>::new();
    program
        .parse(
            "stage @qec fn @prepare() -> i64;
             stage @qec mod @other { code @gate; }
             stage @qec mod @uarch {
                 zone @gate;
                 specialize fn @prepare() -> i64 cfg { ^entry() {
                     use_zone @gate;
                     %v = constant 1 -> i64;
                     ret %v;
                 } };
             }",
        )
        .unwrap();

    let stage_id = program.stage_by_name("qec").unwrap();
    let stage = program.stage(stage_id).unwrap();
    let module = program.resolve_module::<Lang>("uarch", stage_id).unwrap();
    let mut members = module.members(stage);
    let zone = members.next().unwrap();
    let function = members.next().unwrap();
    let cfg = function.cfgs(stage).next().unwrap();
    let entry = cfg.blocks(stage).next().unwrap();
    let use_site = entry.statements(stage).next().unwrap();
    let Lang::UseZone { target } = use_site.definition(stage) else {
        panic!("expected a zone reference");
    };

    assert_eq!(target, &ModuleSymbolRef::local("gate"));
    assert_eq!(
        stage.resolve_module_symbol(target, use_site.enclosing_module(stage)),
        Ok(zone)
    );
}

#[test]
fn duplicate_names_fail_before_attachment_and_are_retryable() {
    let mut program = Program::<StageInfo<Lang>>::new();
    let stage = program.add_stage().stage(StageInfo::default()).new();
    let error = program
        .parse_module(stage, "mod @a { zone @gate; code @gate; }")
        .unwrap_err();
    assert!(error.to_string().contains("duplicate module symbol @gate"));
    assert!(program.resolve_module::<Lang>("a", stage).is_none());
    program
        .parse_module(stage, "mod @a { zone @gate; }")
        .unwrap();
    program
        .parse_module(stage, "mod @b { zone @gate; }")
        .unwrap();
    let a = program
        .resolve_module_symbol::<Lang>(stage, &ModuleSymbolRef::qualified("a", "gate"))
        .unwrap();
    let b = program
        .resolve_module_symbol::<Lang>(stage, &ModuleSymbolRef::qualified("b", "gate"))
        .unwrap();
    assert_ne!(a, b);
}

#[test]
fn checked_attach_rejects_duplicate_without_changing_lookup() {
    let mut builder = BuilderStageInfo::<Lang>::default();
    let gate = builder.symbol_table_mut().intern("gate".into());
    let first = builder
        .statement()
        .definition(Lang::Zone { name: gate })
        .new();
    let second = builder
        .statement()
        .definition(Lang::Code { name: gate })
        .new();
    let module = builder.module().members(vec![first]).new();
    assert!(
        builder
            .try_add_module_member(module, second)
            .unwrap_err()
            .contains("duplicate module symbol")
    );
    let stage = builder.finalize().unwrap();
    assert_eq!(module.members(&stage).collect::<Vec<_>>(), [first]);
    assert_eq!(
        stage
            .resolve_module_symbol(&ModuleSymbolRef::local("gate"), Some(module))
            .unwrap(),
        first
    );
}

#[test]
fn consumer_checks_target_kind_at_the_use() {
    let mut program = Program::<StageInfo<Lang>>::new();
    let stage = program.add_stage().stage(StageInfo::default()).new();
    let module = program
        .parse_module(stage, "mod @uarch { use_zone @uarch::@code; code @code; }")
        .unwrap();
    let info = program.stage(stage).unwrap();
    let use_site = module.members(info).next().unwrap();
    let Lang::UseZone { target } = use_site.definition(info) else {
        panic!("expected use")
    };
    let resolved = program
        .resolve_module_symbol::<Lang>(stage, target)
        .unwrap();
    // Core resolution succeeds; the consumer owns the zone-kind requirement.
    let diagnostic = match resolved.definition(info) {
        Lang::Zone { .. } => Ok(()),
        _ => Err(format!("{use_site:?}: expected zone at {target}")),
    };
    assert_eq!(
        diagnostic.unwrap_err(),
        format!("{use_site:?}: expected zone at @uarch::@code")
    );
}
