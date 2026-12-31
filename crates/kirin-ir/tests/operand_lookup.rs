//! Invalid handles must retain their concrete type and ID in diagnostics.
mod common;

use common::BuilderDialect;
use kirin_ir::{GetInfo, Id, SSAValue, StageInfo, Statement, TestSSAValue};

#[test]
#[should_panic(
    expected = "Expected to find info for ID SSAValue(42) in stage, but none was found."
)]
fn missing_ssa_value() {
    let stage = StageInfo::<BuilderDialect>::default();
    let value = SSAValue::from(TestSSAValue(42));
    assert!(value.get_info(&stage).is_none());
    value.expect_info(&stage);
}

#[test]
#[should_panic(
    expected = "Expected to find info for ID Statement(17) in stage, but none was found."
)]
fn missing_statement() {
    let stage = StageInfo::<BuilderDialect>::default();
    let statement = Statement::from(Id::from(TestSSAValue(17)));
    assert!(statement.get_info(&stage).is_none());
    statement.expect_info(&stage);
}
