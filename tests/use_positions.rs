#![cfg(all(feature = "serde", feature = "use-positions"))]

use kirin::ir::{BuilderStageInfo, GetInfo, StageInfo, verify_derived};
use kirin_arith::ArithType;
use kirin_test_languages::ArithFunctionLanguage;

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
    // Force a swap and a re-append before serialization. Rebuilding must
    // preserve this order, even when it differs from statement order.
    let mut rw = Rewriter::new(&mut stage);
    rw.replace_operand(stmts[20], 1, y).unwrap();
    rw.replace_operand(stmts[20], 1, x).unwrap();
    verify_derived(rw.stage()).unwrap();
    drop(rw);
    let bytes = serde_json::to_vec(&stage).unwrap();
    let mut wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        wire["ssas"]["items"][kirin::ir::Id::from(x).raw()]["data"]["uses"]
            .as_array()
            .unwrap()
            .len(),
        x.expect_info(&stage).uses().len()
    );
    assert!(wire.get("positions").is_none());
    wire["ssas"]["items"][kirin::ir::Id::from(x).raw()]["data"]["uses"][70]["StatementOperand"]["stmt"] =
        serde_json::json!(usize::MAX);
    let error = serde_json::from_value::<StageInfo<ArithFunctionLanguage>>(wire).unwrap_err();
    assert!(error.to_string().contains("unknown use site statement"));
    let mut restored: StageInfo<ArithFunctionLanguage> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(serde_json::to_vec(&restored).unwrap(), bytes);
    verify_derived(&restored).unwrap();
    assert_eq!(x.expect_info(&restored).uses().len(), 80);
    let mut rw = Rewriter::new(&mut restored);
    assert_eq!(
        rw.replace_operand(stmts[30], 1, dead),
        Err(RewriteError::UnknownValue(dead))
    );
    for &stmt in &stmts {
        assert_eq!(rw.replace_operand(stmt, 1, y).unwrap(), x);
    }
    assert_eq!(x.expect_info(rw.stage()).uses().len(), 40);
    assert_eq!(y.expect_info(rw.stage()).uses().len(), 40);
    verify_derived(rw.stage()).unwrap();
}
