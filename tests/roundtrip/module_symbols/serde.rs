use kirin::ir::ModuleSymbolRef;
use kirin::parsers::ParseModuleText;
use kirin::prelude::*;
use kirin_test_languages::ModuleSymbolLanguage as Lang;

#[test]
fn serde_rebuilds_module_symbol_index_and_rejects_duplicate_names() {
    let mut stage = StageInfo::<Lang>::default();
    ParseModuleText::parse_module(&mut stage, (), "mod @uarch { zone @gate; code @code; }")
        .unwrap();
    let reference = ModuleSymbolRef::qualified("uarch", "gate");
    let expected = stage.resolve_module_symbol(&reference, None).unwrap();
    let json = serde_json::to_string(&stage).unwrap();
    let restored: StageInfo<Lang> = serde_json::from_str(&json).unwrap();
    assert_eq!(
        restored.resolve_module_symbol(&reference, None).unwrap(),
        expected
    );
    let name = stage.symbol_table().lookup("gate").unwrap();
    let code = stage.symbol_table().lookup("code").unwrap();
    // Same module, two different operation kinds declaring the same name.
    let corrupt = json.replace(
        &format!("\"Code\":{{\"name\":{}}}", usize::from(code)),
        &format!("\"Code\":{{\"name\":{}}}", usize::from(name)),
    );
    assert_ne!(json, corrupt);
    assert!(
        serde_json::from_str::<StageInfo<Lang>>(&corrupt)
            .unwrap_err()
            .to_string()
            .contains("duplicate module symbol")
    );
}

#[test]
fn serde_rejects_a_named_statement_missing_from_its_module_member_list() {
    let mut stage = StageInfo::<Lang>::default();
    ParseModuleText::parse_module(&mut stage, (), "mod @uarch { zone @gate; }").unwrap();

    let mut serialized = serde_json::to_value(&stage).unwrap();
    let members = &mut serialized["nodes"]["modules"]["items"][0]["data"]["members"];
    assert_eq!(members["len"], 1);
    // The statement's parent still names this module, but the list is empty.
    *members = serde_json::json!({ "head": null, "tail": null, "len": 0 });

    let error = serde_json::from_value::<StageInfo<Lang>>(serialized).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("named statement is not in its module's member list")
    );
}

#[test]
fn serde_restored_consumer_resolves_its_cross_stage_reference() {
    let mut program = Program::<StageInfo<Lang>>::new();
    program
        .parse(
            "stage @qec mod @uarch { code @gate; use_zone @uarch::@gate; }
             stage @architecture mod @uarch { zone @gate; }",
        )
        .unwrap();
    let encoded = serde_json::to_string(&program).unwrap();
    let restored: Program<StageInfo<Lang>> = serde_json::from_str(&encoded).unwrap();

    let qec_id = restored.stage_by_name("qec").unwrap();
    let qec = restored.stage(qec_id).unwrap();
    let consumer = restored.resolve_module::<Lang>("uarch", qec_id).unwrap();
    let use_zone = consumer.members(qec).nth(1).unwrap();
    let Lang::UseZone { target: reference } = use_zone.definition(qec) else {
        panic!("expected a zone reference");
    };
    assert_eq!(reference, &ModuleSymbolRef::qualified("uarch", "gate"));
    let architecture = restored.stage_by_name("architecture").unwrap();
    let target = restored
        .resolve_module_symbol::<Lang>(architecture, reference)
        .unwrap();
    assert_eq!(
        target,
        restored
            .resolve_module::<Lang>("uarch", architecture)
            .unwrap()
            .members(restored.stage(architecture).unwrap())
            .next()
            .unwrap()
    );
    assert!(matches!(
        target.definition(restored.stage(architecture).unwrap()),
        Lang::Zone { .. }
    ));
}
