mod common;

use common::{BuilderDialect, TestType, new_stage};
use kirin_ir::{FinalizeError, GetInfo, SSAKind, SSAValue};

#[test]
fn named_results_resolve_in_order_on_the_owning_statement() {
    let mut stage = new_stage();
    let names = vec![String::from("left"), String::from("right")];
    let results = stage.named_results(&names);
    // A different statement can be built before these placeholders are used.
    let nop = stage.statement().definition(BuilderDialect::Nop).new();
    let split = stage
        .statement()
        .definition(BuilderDialect::Split(results[0], results[1]))
        .new();
    stage.block().stmt(nop).stmt(split).new();

    let stage = stage.finalize().unwrap();
    assert_eq!(results.len(), names.len());
    for (index, result) in results.into_iter().enumerate() {
        let info = SSAValue::from(result).expect_info(&stage);
        assert_eq!(info.kind(), &SSAKind::Result(split, index));
        assert_eq!(info.ty(), &TestType::Any);
        assert_eq!(
            stage.symbol_table().resolve(info.name().unwrap()),
            Some(&names[index])
        );
    }
}

#[test]
fn empty_result_list_does_not_allocate_placeholders() {
    let mut stage = new_stage();
    assert!(stage.named_results(std::iter::empty::<&str>()).is_empty());
    stage.finalize().unwrap();
}

#[test]
fn each_result_must_be_used_by_a_definition() {
    let mut stage = new_stage();
    let results = stage.named_results(["x"]);
    assert!(matches!(
        stage.finalize(),
        Err(FinalizeError::UnresolvedSSA(id)) if id == results[0].into()
    ));
}
