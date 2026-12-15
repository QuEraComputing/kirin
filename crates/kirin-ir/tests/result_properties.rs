mod common;

use common::{BuilderDialect, TestType, make_split, new_stage};
use kirin_ir::query::ResultProperties;
use kirin_ir::{
    Dialect, GetInfo, HasResults, ResultValue, Rewriter, SSAValue, StageInfo, Statement,
    TestSSAValue, verify_derived,
};

/// A dialect-generic pass: it names no variant and works for any `L`.
fn producers<L: Dialect>(
    stage: &StageInfo<L>,
    statements: impl IntoIterator<Item = Statement>,
) -> ResultProperties<'_, L, (Statement, usize)> {
    stage.result_properties_of(statements, |stmt, op| {
        op.results()
            .enumerate()
            .map(move |(pos, &r)| (r, (stmt, pos)))
    })
}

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

    let first = stage.result_properties(|_, op| match op {
        BuilderDialect::Split(left, _) => Some((*left, ())),
        _ => None,
    });
    assert_eq!(first.get(a), Some(&()));
    assert_eq!(first.get(x), Some(&()));
    assert_eq!(first.get(b), None);
    assert_eq!(first.get(arg), None);
    assert_eq!(first.get(SSAValue::from(TestSSAValue(123456))), None);
    let selected: Vec<SSAValue> = first.iter().map(|(r, _)| r.into()).collect();
    assert_eq!(selected, vec![x, a]);

    Rewriter::new(&mut stage).erase_statement(dead).unwrap();
    verify_derived(&stage).unwrap();
    let table = stage.result_properties(|stmt, op| {
        op.results()
            .enumerate()
            .map(move |(pos, &r)| (r, (stmt, pos)))
    });
    assert_eq!(table.get(x), None);
    assert_eq!(table.get(arg), None);
    assert_eq!(table.get(a), Some(&(live, 0)));
    assert_eq!(table.get(b), Some(&(live, 1)));
}

#[test]
fn scoped_scan_sees_only_the_given_statements() {
    let mut builder = new_stage();
    let (outside, x, y) = make_split(&mut builder);
    let (inside, a, b) = make_split(&mut builder);
    builder.block().stmt(outside).new();
    let block = builder.block().stmt(inside).new();
    let stage = builder.finalize().unwrap();

    let table = producers(&stage, block.statements(&stage));
    assert_eq!(table.get(x), None);
    assert_eq!(table.get(y), None);
    let entries: Vec<(SSAValue, (Statement, usize))> =
        table.iter().map(|(r, &p)| (r.into(), p)).collect();
    assert_eq!(entries, vec![(a, (inside, 0)), (b, (inside, 1))]);
}

#[test]
fn empty_stage_selects_nothing() {
    let stage = new_stage().finalize().unwrap();
    let table = stage.result_properties(|_, op| op.results().map(|&r| (r, String::new())));
    assert_eq!(table.iter().count(), 0);
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "is not a result of the visited statement")]
fn foreign_result_is_rejected_in_debug_builds() {
    let mut builder = new_stage();
    let (first, x, _) = make_split(&mut builder);
    let (second, _, _) = make_split(&mut builder);
    builder.block().stmt(first).stmt(second).new();
    let stage = builder.finalize().unwrap();
    let foreign = ResultValue::from(x);
    let _ = stage.result_properties_of([second], |_, _| Some((foreign, ())));
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "was emitted twice")]
fn repeated_result_is_rejected_in_debug_builds() {
    let mut builder = new_stage();
    let (stmt, _, _) = make_split(&mut builder);
    builder.block().stmt(stmt).new();
    let stage = builder.finalize().unwrap();
    let _ = stage.result_properties_of([stmt, stmt], |_, op| {
        op.results().map(|&r| (r, ())).collect::<Vec<_>>()
    });
}
