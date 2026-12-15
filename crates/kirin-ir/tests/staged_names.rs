//! Staged-name lookup must follow the current declarations, independent of
//! cache construction and previous builder sessions.
mod common;

use common::{BuilderDialect, TestType, new_stage};
use kirin_ir::{
    BuilderStageInfo, GlobalSymbol, Signature, StagedFunction, StagedFunctionConflictKind,
    StagedFunctionError, StagedNamePolicy,
};

fn add(
    stage: &mut BuilderStageInfo<BuilderDialect>,
    key: usize,
    ty: TestType,
) -> Result<StagedFunction, StagedFunctionError<BuilderDialect>> {
    stage
        .staged_function()
        .name(GlobalSymbol::from(key))
        .signature(Signature::new().takes([ty.clone()]).returns(ty))
        .new()
}

#[test]
fn multiple_dispatch_and_redefinition_keep_live_conflicts_in_declaration_order() {
    let mut builder = new_stage();
    builder.set_staged_name_policy(StagedNamePolicy::MultipleDispatch);
    let first = add(&mut builder, 18, TestType::I32).unwrap();
    add(&mut builder, 20, TestType::I32).unwrap();
    let second = add(&mut builder, 18, TestType::I64).unwrap();
    let mut stage = builder.finalize().unwrap();
    stage.with_builder(|builder| {
        builder.set_staged_name_policy(StagedNamePolicy::SingleInterface);
        let duplicate = add(builder, 18, TestType::I64).unwrap_err();
        assert_eq!(
            duplicate.conflict_kind,
            StagedFunctionConflictKind::DuplicateSignature
        );
        assert_eq!(duplicate.conflicting, [second]);
        let mismatch = add(builder, 18, TestType::Any).unwrap_err();
        assert_eq!(mismatch.conflicting, [first, second]);
        let replacement = builder.redefine_staged_function(mismatch);
        assert_eq!(
            add(builder, 18, TestType::I32).unwrap_err().conflicting,
            [replacement]
        );
    });
}

#[test]
fn cloned_stage_indexes_existing_names_and_keeps_new_names_local() {
    let mut builder = new_stage();
    let mut names = Vec::new();
    for i in 0..1024 {
        names.push(add(&mut builder, i, TestType::I64).unwrap());
    }
    let mut stage = builder.finalize().unwrap();
    let mut other = stage.clone();
    other.with_builder(|builder| {
        for (i, id) in names.into_iter().enumerate().rev() {
            assert_eq!(
                add(builder, i, TestType::I64).unwrap_err().conflicting,
                [id]
            );
        }
        add(builder, 2048, TestType::Any).unwrap();
    });
    stage.with_builder(|builder| add(builder, 2048, TestType::Any).unwrap());
}
