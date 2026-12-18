#![cfg(feature = "serde")]

use kirin::ir::{BuilderStageInfo, GetInfo, StageInfo, verify_derived};
use kirin_arith::ArithType;
use kirin_test_languages::ArithFunctionLanguage;

#[test]
fn rewritten_use_order_survives_a_stage_round_trip() {
    use kirin::ir::{Rewriter, SSAValue};
    use kirin_arith::Arith;
    let mut builder = BuilderStageInfo::<ArithFunctionLanguage>::default();
    let arg = builder.block_argument().index(0);
    let a = Arith::<ArithType>::op_add(&mut builder, arg, arg);
    let b = Arith::<ArithType>::op_add(&mut builder, arg, arg);
    let block = builder
        .block()
        .argument(ArithType::I64)
        .argument(ArithType::I64)
        .stmt(a.id)
        .stmt(b.id)
        .new();
    let mut stage = builder.finalize().unwrap();
    let args = block.expect_info(&stage).arguments();
    let (x, y) = (SSAValue::from(args[0]), SSAValue::from(args[1]));
    Rewriter::new(&mut stage)
        .replace_operand(a.id, 0, y)
        .unwrap();
    let bytes = serde_json::to_vec(&stage).unwrap();
    let wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        wire["ssas"]["items"][kirin::ir::Id::from(x).raw()]["data"]["uses"]
            .as_array()
            .unwrap()
            .len(),
        stage.uses(x).len()
    );
    let mut restored: StageInfo<ArithFunctionLanguage> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(serde_json::to_vec(&restored).unwrap(), bytes);
    assert_eq!(stage.uses(x), restored.uses(x));
    verify_derived(&restored).unwrap();
    Rewriter::new(&mut restored)
        .replace_operand(b.id, 1, y)
        .unwrap();
    verify_derived(&restored).unwrap();
}

#[test]
fn long_lists_and_unbound_results_rebuild_after_deserialization() {
    use kirin::ir::{RewriteError, Rewriter, SSAValue};
    use kirin_arith::Arith;
    let mut builder = BuilderStageInfo::<ArithFunctionLanguage>::default();
    let x = builder.block_argument().index(0);
    let stmts: Vec<_> = (0..40)
        .map(|_| Arith::<ArithType>::op_add(&mut builder, x, x).id)
        .collect();
    let mut block = builder
        .block()
        .argument(ArithType::I64)
        .argument(ArithType::I64);
    for &stmt in &stmts {
        block = block.stmt(stmt);
    }
    let block = block.new();
    let mut stage = builder.finalize().unwrap();
    let args = block.expect_info(&stage).arguments();
    let (x, y) = (SSAValue::from(args[0]), SSAValue::from(args[1]));
    let dead = SSAValue::from(Rewriter::new(&mut stage).new_result(ArithType::I64));
    let bytes = serde_json::to_vec(&stage).unwrap();
    let wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        wire["ssas"]["items"][kirin::ir::Id::from(x).raw()]["data"]["uses"]
            .as_array()
            .unwrap()
            .len(),
        stage.uses(x).len()
    );
    let mut restored: StageInfo<ArithFunctionLanguage> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(serde_json::to_vec(&restored).unwrap(), bytes);
    verify_derived(&restored).unwrap();
    assert_eq!(restored.uses(x).len(), 80);
    let mut rw = Rewriter::new(&mut restored);
    assert_eq!(
        rw.replace_operand(stmts[30], 1, dead),
        Err(RewriteError::UnknownValue(dead))
    );
    for &stmt in &stmts {
        assert_eq!(rw.replace_operand(stmt, 1, y).unwrap(), x);
    }
    assert_eq!(rw.stage().uses(x).len(), 40);
    assert_eq!(rw.stage().uses(y).len(), 40);
    verify_derived(rw.stage()).unwrap();
}

#[test]
fn a_standalone_ssa_record_encodes_no_uses_in_either_layout() {
    use kirin::ir::SSAValue;
    use kirin_arith::Arith;
    let mut builder = BuilderStageInfo::<ArithFunctionLanguage>::default();
    let arg = builder.block_argument().index(0);
    let add = Arith::<ArithType>::op_add(&mut builder, arg, arg);
    let block = builder.block().argument(ArithType::I64).stmt(add.id).new();
    let stage = builder.finalize().unwrap();
    let x = SSAValue::from(block.expect_info(&stage).arguments()[0]);
    assert_eq!(stage.uses(x).len(), 2);
    let record = serde_json::to_value(x.expect_info(&stage)).unwrap();
    assert!(record.get("uses").is_none());
    let wire = serde_json::to_value(&stage).unwrap();
    let raw = kirin::ir::Id::from(x).raw();
    assert_eq!(
        wire["ssas"]["items"][raw]["data"]["uses"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
