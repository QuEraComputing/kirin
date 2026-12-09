//! Integration tests for staged function policies, specialization, redefine,
//! and signature matching.

mod common;

use common::{BuilderDialect, TestType, new_stage};
use kirin_ir::*;

fn sig(ty: TestType) -> Signature<TestType> {
    Signature::new().takes([ty.clone()]).returns(ty)
}

// --- Staged function name policy tests ---

#[test]
fn staged_name_policy_defaults_to_single_interface() {
    let mut gs: InternTable<String, GlobalSymbol> = InternTable::default();
    let foo = gs.intern("foo".to_string());
    let mut stage = new_stage();
    assert_eq!(
        stage.staged_name_policy(),
        StagedNamePolicy::SingleInterface
    );

    stage
        .staged_function()
        .name(foo)
        .signature(sig(TestType::I32))
        .new()
        .expect("first staged function should be created");

    let err = stage
        .staged_function()
        .name(foo)
        .signature(sig(TestType::I64))
        .new()
        .expect_err("same name + different signature should fail by default");

    assert_eq!(
        err.conflict_kind,
        StagedFunctionConflictKind::SignatureMismatchUnderSingleInterface
    );
}

#[test]
fn staged_name_policy_multiple_dispatch_allows_different_signatures() {
    let mut gs: InternTable<String, GlobalSymbol> = InternTable::default();
    let foo = gs.intern("foo".to_string());
    let mut stage = new_stage();
    stage.set_staged_name_policy(StagedNamePolicy::MultipleDispatch);

    stage
        .staged_function()
        .name(foo)
        .signature(sig(TestType::I32))
        .new()
        .expect("first staged function should be created");

    stage
        .staged_function()
        .name(foo)
        .signature(sig(TestType::I64))
        .new()
        .expect("same name + different signature should be allowed under MultipleDispatch");
}

#[test]
fn duplicate_signature_is_rejected_even_with_multiple_dispatch() {
    let mut gs: InternTable<String, GlobalSymbol> = InternTable::default();
    let foo = gs.intern("foo".to_string());
    let mut stage = new_stage();
    stage.set_staged_name_policy(StagedNamePolicy::MultipleDispatch);

    let i32_sig = sig(TestType::I32);
    stage
        .staged_function()
        .name(foo)
        .signature(i32_sig.clone())
        .new()
        .expect("first staged function should be created");

    let err = stage
        .staged_function()
        .name(foo)
        .signature(i32_sig)
        .new()
        .expect_err("duplicate (name, signature) should still fail");

    assert_eq!(
        err.conflict_kind,
        StagedFunctionConflictKind::DuplicateSignature
    );
}

// --- Specialize / Redefine tests ---

#[test]
fn specialize_success_and_duplicate_error() {
    let mut stage = new_stage();

    let sf = stage.staged_function().new().unwrap();

    let definition1 = stage.statement().definition(BuilderDialect::Return).new();
    let _spec1 = stage
        .specialize()
        .staged_func(sf)
        .definition(definition1)
        .new()
        .expect("first specialize should succeed");

    let definition2 = stage.statement().definition(BuilderDialect::Return).new();
    let Err(SpecializeError::Duplicate(err)) = stage
        .specialize()
        .staged_func(sf)
        .definition(definition2)
        .new()
    else {
        panic!("duplicate signature should fail");
    };

    assert_eq!(err.conflicting.len(), 1);
}

#[test]
fn redefine_specialization_invalidates_and_registers() {
    let mut stage = new_stage();
    let sf = stage.staged_function().new().unwrap();

    let definition1 = stage.statement().definition(BuilderDialect::Return).new();
    let spec1 = stage
        .specialize()
        .staged_func(sf)
        .definition(definition1)
        .new()
        .unwrap();

    let definition2 = stage.statement().definition(BuilderDialect::Return).new();
    let Err(SpecializeError::Duplicate(err)) = stage
        .specialize()
        .staged_func(sf)
        .definition(definition2)
        .new()
    else {
        panic!("duplicate");
    };

    let spec2 = stage.redefine_specialization(err);

    let stage = stage.finalize().unwrap();
    let old = spec1.get_info(&stage).unwrap();
    assert!(old.is_invalidated());

    let new = spec2.get_info(&stage).unwrap();
    assert!(!new.is_invalidated());
}

#[test]
fn redefine_staged_function_invalidates_and_registers() {
    let mut gs: InternTable<String, GlobalSymbol> = InternTable::default();
    let foo = gs.intern("foo".to_string());
    let mut stage = new_stage();

    let sf1 = stage.staged_function().name(foo).new().unwrap();
    let definition = stage.statement().definition(BuilderDialect::Return).new();
    let spec1 = stage
        .specialize()
        .staged_func(sf1)
        .definition(definition)
        .new()
        .unwrap();

    let err = stage
        .staged_function()
        .name(foo)
        .new()
        .expect_err("duplicate signature");

    let sf2 = stage.redefine_staged_function(err);

    let stage = stage.finalize().unwrap();
    let old_info = sf1.get_info(&stage).unwrap();
    assert!(old_info.is_invalidated());
    // The old function's specializations go with it.
    assert!(spec1.get_info(&stage).unwrap().is_invalidated());

    let new_info = sf2.get_info(&stage).unwrap();
    assert!(!new_info.is_invalidated());
}

#[test]
fn specialize_rejects_an_invalidated_staged_function() {
    let mut gs: InternTable<String, GlobalSymbol> = InternTable::default();
    let foo = gs.intern("foo".to_string());
    let mut stage = new_stage();

    let sf1 = stage.staged_function().name(foo).new().unwrap();
    let err = stage
        .staged_function()
        .name(foo)
        .new()
        .expect_err("duplicate signature");
    stage.redefine_staged_function(err);

    let definition = stage.statement().definition(BuilderDialect::Return).new();
    let result = stage
        .specialize()
        .staged_func(sf1)
        .definition(definition)
        .new();
    assert!(matches!(
        result,
        Err(SpecializeError::InvalidatedStagedFunction(sf)) if sf == sf1
    ));

    let stage = stage.finalize().unwrap();
    assert!(sf1.get_info(&stage).unwrap().specializations().is_empty());
}

// --- StagedFunctionInfo::all_matching tests ---

#[test]
fn staged_function_all_matching_returns_most_specific() {
    let mut stage = new_stage();
    let sf = stage.staged_function().new().unwrap();

    let definition1 = stage.statement().definition(BuilderDialect::Return).new();
    let sig_i32 = Signature::new()
        .takes([TestType::I32])
        .returns(TestType::Any);
    let _spec1 = stage
        .specialize()
        .staged_func(sf)
        .signature(sig_i32.clone())
        .definition(definition1)
        .new()
        .unwrap();

    let definition2 = stage.statement().definition(BuilderDialect::Return).new();
    let sig_i64 = Signature::new()
        .takes([TestType::I64])
        .returns(TestType::Any);
    let _spec2 = stage
        .specialize()
        .staged_func(sf)
        .signature(sig_i64)
        .definition(definition2)
        .new()
        .unwrap();

    let stage = stage.finalize().unwrap();
    let sf_info = sf.get_info(&stage).unwrap();

    let matches = sf_info.all_matching::<ExactSemantics>(&sig_i32);
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].0.signature(), &sig_i32);
}

#[test]
fn staged_function_all_matching_excludes_invalidated() {
    let mut stage = new_stage();
    let sf = stage.staged_function().new().unwrap();

    let definition1 = stage.statement().definition(BuilderDialect::Return).new();
    let default_sig: Signature<TestType> = Signature::placeholder();
    let spec1 = stage
        .specialize()
        .staged_func(sf)
        .definition(definition1)
        .new()
        .unwrap();

    // Invalidate spec1 by redefining
    let definition2 = stage.statement().definition(BuilderDialect::Return).new();
    let Err(SpecializeError::Duplicate(err)) = stage
        .specialize()
        .staged_func(sf)
        .definition(definition2)
        .new()
    else {
        panic!("duplicate");
    };
    let _spec2 = stage.redefine_specialization(err);

    let stage = stage.finalize().unwrap();
    let sf_info = sf.get_info(&stage).unwrap();
    let matches = sf_info.all_matching::<ExactSemantics>(&default_sig);

    assert_eq!(matches.len(), 1);

    let old = spec1.get_info(&stage).unwrap();
    assert!(old.is_invalidated());
}

#[test]
fn staged_function_unique_live_specialization_returns_only_live_specialization() {
    let mut stage = new_stage();
    let sf = stage.staged_function().new().unwrap();

    let definition = stage.statement().definition(BuilderDialect::Return).new();
    let spec = stage
        .specialize()
        .staged_func(sf)
        .definition(definition)
        .new()
        .unwrap();

    let stage = stage.finalize().unwrap();
    let sf_info = sf.get_info(&stage).unwrap();

    assert_eq!(sf_info.unique_live_specialization().unwrap(), spec);
}

#[test]
fn staged_function_unique_live_specialization_rejects_ambiguous_live_set() {
    let mut stage = new_stage();
    let sf = stage.staged_function().new().unwrap();

    let definition1 = stage.statement().definition(BuilderDialect::Return).new();
    let sig_i32 = Signature::new()
        .takes([TestType::I32])
        .returns(TestType::Any);
    stage
        .specialize()
        .staged_func(sf)
        .signature(sig_i32)
        .definition(definition1)
        .new()
        .unwrap();

    let definition2 = stage.statement().definition(BuilderDialect::Return).new();
    let sig_i64 = Signature::new()
        .takes([TestType::I64])
        .returns(TestType::Any);
    stage
        .specialize()
        .staged_func(sf)
        .signature(sig_i64)
        .definition(definition2)
        .new()
        .unwrap();

    let stage = stage.finalize().unwrap();
    let sf_info = sf.get_info(&stage).unwrap();

    assert_eq!(
        sf_info.unique_live_specialization(),
        Err(UniqueLiveSpecializationError::Ambiguous { count: 2 })
    );
}

#[test]
fn program_resolve_function_uses_stage_local_symbol_table() {
    let mut program: Program<StageInfo<BuilderDialect>> = Program::new();
    let stage_id = program
        .add_stage()
        .stage(StageInfo::default())
        .name("test")
        .new();
    let func = program.function().name("target").new().unwrap();
    let target = {
        let stage = program.stage_mut(stage_id).unwrap();
        stage.symbol_table_mut().intern("target".to_string())
    };

    let stage = program.stage(stage_id).unwrap();
    assert_eq!(program.resolve_function(stage, target), Some(func));
}

#[test]
fn program_unique_live_specialization_resolves_a_function_at_a_stage() {
    let mut program: Program<StageInfo<BuilderDialect>> = Program::new();
    let stage_id = program.add_stage().stage(StageInfo::default()).new();
    let definition = program
        .stage_mut(stage_id)
        .unwrap()
        .with_builder(|b| b.statement().definition(BuilderDialect::Return).new());
    let (func, _, spec) = program
        .define_function::<BuilderDialect>()
        .stage(stage_id)
        .definition(definition)
        .new()
        .unwrap();

    assert_eq!(program.unique_live_specialization(func, stage_id), Ok(spec));

    let other_stage = program.add_stage().stage(StageInfo::default()).new();
    assert_eq!(
        program.unique_live_specialization(func, other_stage),
        Err(UniqueLiveSpecializationError::NoSpecialization)
    );
}

#[test]
fn program_unique_live_specialization_rejects_ambiguous_live_set() {
    let mut program: Program<StageInfo<BuilderDialect>> = Program::new();
    let stage_id = program.add_stage().stage(StageInfo::default()).new();
    let func = program.function().name("f").new().unwrap();
    let sf = program
        .staged_function::<BuilderDialect>()
        .func(func)
        .stage(stage_id)
        .new()
        .unwrap();
    program.stage_mut(stage_id).unwrap().with_builder(|b| {
        for ty in [TestType::I32, TestType::I64] {
            let definition = b.statement().definition(BuilderDialect::Return).new();
            b.specialize()
                .staged_func(sf)
                .signature(Signature::new().takes([ty]).returns(TestType::Any))
                .definition(definition)
                .new()
                .unwrap();
        }
    });

    assert_eq!(
        program.unique_live_specialization(func, stage_id),
        Err(UniqueLiveSpecializationError::Ambiguous { count: 2 })
    );
}
