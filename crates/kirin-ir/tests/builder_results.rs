mod common;

use common::{BuilderDialect, TestType, new_stage};
use kirin_ir::{BuilderSSAKind, FinalizeError, GetInfo, ResultValue, SSAKind, SSAValue};

#[test]
fn statement_results_resolve_on_the_owning_statement() {
    let mut stage = new_stage();
    let names = ["left", "right"];
    let results: Vec<_> = names
        .iter()
        .map(|&name| stage.statement_result().name(name).ty(TestType::I32).new())
        .collect();
    // A different statement can be built before these placeholders are used.
    let nop = stage.statement().definition(BuilderDialect::Nop).new();
    let split = stage
        .statement()
        .definition(BuilderDialect::Split(results[0], results[1]))
        .new();
    stage.block().stmt(nop).stmt(split).new();

    let stage = stage.finalize().unwrap();
    for (index, result) in results.into_iter().enumerate() {
        let info = SSAValue::from(result).expect_info(&stage);
        assert_eq!(info.kind(), &SSAKind::Result(split, index));
        assert_eq!(info.ty(), &TestType::I32);
        assert_eq!(
            stage.symbol_table().resolve(info.name().unwrap()).unwrap(),
            names[index]
        );
    }
}

#[test]
fn results_are_indexed_by_their_position_in_the_definition() {
    let mut stage = new_stage();
    let a = stage.statement_result().ty(TestType::I32).new();
    let b = stage.statement_result().ty(TestType::I32).new();
    // Allocated a, b; placed b, a.
    let split = stage
        .statement()
        .definition(BuilderDialect::Split(b, a))
        .new();
    let stage = stage.finalize().unwrap();
    assert_eq!(
        SSAValue::from(b).expect_info(&stage).kind(),
        &SSAKind::Result(split, 0)
    );
    assert_eq!(
        SSAValue::from(a).expect_info(&stage).kind(),
        &SSAKind::Result(split, 1)
    );
}

#[test]
#[should_panic(expected = "is already Result")]
fn a_result_cannot_be_reused_by_a_second_statement() {
    let mut stage = new_stage();
    let a = stage.statement_result().ty(TestType::I32).new();
    let b = stage.statement_result().ty(TestType::I32).new();
    stage
        .statement()
        .definition(BuilderDialect::Split(a, b))
        .new();
    stage
        .statement()
        .definition(BuilderDialect::Split(a, b))
        .new();
}

#[test]
#[should_panic(expected = "is already Result")]
fn a_result_cannot_fill_two_slots_of_one_statement() {
    let mut stage = new_stage();
    let a = stage.statement_result().ty(TestType::I32).new();
    stage
        .statement()
        .definition(BuilderDialect::Split(a, a))
        .new();
}

#[test]
#[should_panic(expected = "is not allocated")]
fn a_result_must_be_allocated_before_its_statement() {
    let mut stage = new_stage();
    let reserved: ResultValue = stage.ssa_arena().next_id().into();
    stage
        .statement()
        .definition(BuilderDialect::Wire(reserved))
        .new();
}

#[test]
#[should_panic(expected = "is already Test")]
fn a_value_that_is_not_a_result_placeholder_cannot_be_a_result() {
    let mut stage = new_stage();
    let a = stage.statement_result().ty(TestType::I32).new();
    let other: ResultValue = stage
        .ssa()
        .ty(TestType::I32)
        .kind(BuilderSSAKind::Test)
        .new()
        .into();
    stage
        .statement()
        .definition(BuilderDialect::Split(a, other))
        .new();
}

#[test]
fn an_untyped_result_fails_finalize() {
    let mut stage = new_stage();
    let r = stage.statement_result().name("x").new();
    stage
        .statement()
        .definition(BuilderDialect::Compute(SSAValue::from(r), r))
        .new();
    assert!(matches!(
        stage.finalize(),
        Err(FinalizeError::MissingType(id)) if id == r.into()
    ));
}

#[test]
fn each_result_must_be_used_by_a_definition() {
    let mut stage = new_stage();
    let result = stage.statement_result().ty(TestType::I32).new();
    assert!(matches!(
        stage.finalize(),
        Err(FinalizeError::UnresolvedSSA(id)) if id == result.into()
    ));
}
