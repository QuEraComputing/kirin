mod common;

use common::{TestType, make_compute, make_split, new_stage};
use kirin_ir::{GetInfo, RewriteError, Rewriter, SSAValue, TestSSAValue, verify_derived};

#[test]
fn setting_a_type_preserves_operand_and_yield_uses() {
    let mut builder = new_stage();
    let (split, x, y) = make_split(&mut builder);
    let (compute, _) = make_compute(&mut builder, x);
    let _graph = builder
        .digraph()
        .node(split)
        .node(compute)
        .yield_value(x)
        .new();
    let mut stage = builder.finalize().unwrap();

    stage.set_ssa_type(x, TestType::I64).unwrap();

    assert_eq!(x.expect_info(&stage).ty(), &TestType::I64);
    assert_eq!(x.expect_info(&stage).uses().len(), 2);
    assert_eq!(y.expect_info(&stage).ty(), &TestType::I32);
    assert_eq!(verify_derived(&stage), Ok(()));
}

#[test]
fn setting_a_type_rejects_deleted_and_missing_values() {
    let mut builder = new_stage();
    let (split, x, _) = make_split(&mut builder);
    let _block = builder.block().stmt(split).new();
    let mut stage = builder.finalize().unwrap();
    Rewriter::new(&mut stage).erase_statement(split).unwrap();

    for value in [x, SSAValue::from(TestSSAValue(9_999))] {
        assert_eq!(
            stage.set_ssa_type(value, TestType::I64),
            Err(RewriteError::UnknownValue(value))
        );
        assert!(value.get_info(&stage).is_none());
    }
    assert_eq!(verify_derived(&stage), Ok(()));
}
