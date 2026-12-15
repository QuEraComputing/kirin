mod common;

use common::{BuilderDialect, TestType, make_split, new_stage};
use kirin_ir::{GetInfo, HasResults, Rewriter, SSAValue, TestSSAValue, verify_derived};

#[test]
fn multiple_results_and_arguments_survive_holes() {
    let mut builder = new_stage();
    let (dead, x, _) = make_split(&mut builder);
    let (live, a, b) = make_split(&mut builder);
    let block = builder
        .block()
        .argument(TestType::I32)
        .stmt(dead)
        .stmt(live)
        .new();
    let mut stage = builder.finalize().unwrap();
    let arg = block.expect_info(&stage).arguments()[0];

    let first = stage.result_properties(|op| match op {
        BuilderDialect::Split(left, _) => Some((*left, ())),
        _ => None,
    });
    assert_eq!(first.storage_bytes(), stage.ssa_arena().len());
    assert_eq!(first.get(a), Some(&()));
    assert_eq!(first.get(x), Some(&()));
    assert_eq!(first.get(b), None);
    assert_eq!(first.get(arg), None);
    assert_eq!(first.get(SSAValue::from(TestSSAValue(123456))), None);

    Rewriter::new(&mut stage).erase_statement(dead).unwrap();
    verify_derived(&stage).unwrap();
    let table = stage.result_properties(|op| {
        op.results()
            .enumerate()
            .map(move |(pos, &r)| (r, (pos, op)))
    });
    assert_eq!(table.get(x), None);
    assert_eq!(table.get(arg), None);
    assert_eq!(table.get(a), Some(&(0, live.definition(table.stage()))));
    assert_eq!(table.get(b), Some(&(1, live.definition(table.stage()))));
}

#[test]
fn empty_stage_needs_no_storage() {
    let stage = new_stage().finalize().unwrap();
    let table = stage.result_properties(|op| op.results().map(|&r| (r, String::new())));
    assert_eq!(table.storage_bytes(), 0);
}
