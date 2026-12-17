use kirin::ir::{
    BuilderStageInfo, GetInfo, RewriteError, Rewriter, SSAValue, StageInfo, Statement,
    verify_derived,
};
use kirin_arith::{Arith, ArithType};
use kirin_test_languages::ArithFunctionLanguage;

type Stage = StageInfo<ArithFunctionLanguage>;

/// A block with arguments `x` and `y` and `count` statements `add x, x`.
fn wide_stage(count: usize) -> (Stage, Vec<Statement>, SSAValue, SSAValue) {
    let mut builder = BuilderStageInfo::<ArithFunctionLanguage>::default();
    let x = builder.block_argument().index(0);
    let stmts: Vec<_> = (0..count)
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
    let stage = builder.finalize().unwrap();
    let args = block.expect_info(&stage).arguments();
    let (x, y) = (SSAValue::from(args[0]), SSAValue::from(args[1]));
    (stage, stmts, x, y)
}

#[test]
fn use_positions_toggle_keeps_use_lists_exact_across_watermarks() {
    // 40 statements read `x` twice: 80 uses, above both watermarks.
    let (mut stage, stmts, x, y) = wide_stage(40);
    assert!(!stage.use_positions());
    stage.set_use_positions(true);
    assert!(stage.use_positions());
    verify_derived(&stage).unwrap();
    let dead = SSAValue::from(Rewriter::new(&mut stage).new_result(ArithType::I64));

    // Move `x`'s uses to `y` one at a time, so both lists cross 64 and 32.
    let mut rw = Rewriter::new(&mut stage);
    assert_eq!(
        rw.replace_operand(stmts[30], 1, dead),
        Err(RewriteError::UnknownValue(dead))
    );
    for &stmt in &stmts {
        assert_eq!(rw.replace_operand(stmt, 1, y).unwrap(), x);
        verify_derived(rw.stage()).unwrap();
    }
    for &stmt in &stmts[..20] {
        assert_eq!(rw.replace_operand(stmt, 0, y).unwrap(), x);
        verify_derived(rw.stage()).unwrap();
    }
    drop(rw);
    assert_eq!(x.expect_info(&stage).uses().len(), 20);
    assert_eq!(y.expect_info(&stage).uses().len(), 60);

    // Turning the cache off and on again rebuilds it from the lists.
    let before = (
        x.expect_info(&stage).uses().to_vec(),
        y.expect_info(&stage).uses().to_vec(),
    );
    stage.set_use_positions(false);
    assert!(!stage.use_positions());
    verify_derived(&stage).unwrap();
    stage.set_use_positions(true);
    verify_derived(&stage).unwrap();
    assert_eq!(x.expect_info(&stage).uses().as_slice(), before.0.as_slice());
    assert_eq!(y.expect_info(&stage).uses().as_slice(), before.1.as_slice());

    // The setting survives `Clone` and `with_builder`.
    let mut copy = stage.clone();
    assert!(copy.use_positions());
    copy.with_builder(|_| ()).unwrap();
    assert!(copy.use_positions());
    let mut rw = Rewriter::new(&mut copy);
    for &stmt in &stmts[20..] {
        assert_eq!(rw.replace_operand(stmt, 0, y).unwrap(), x);
    }
    assert_eq!(y.expect_info(rw.stage()).uses().len(), 80);
    verify_derived(rw.stage()).unwrap();
}

#[cfg(feature = "serde")]
#[test]
fn long_lists_and_unbound_results_rebuild_after_deserialization() {
    let (mut stage, stmts, x, y) = wide_stage(40);
    stage.set_use_positions(true);
    let dead = SSAValue::from(Rewriter::new(&mut stage).new_result(ArithType::I64));
    // Force a swap and a re-append before serialization. Rebuilding must
    // preserve this order, even when it differs from statement order.
    let mut rw = Rewriter::new(&mut stage);
    rw.replace_operand(stmts[20], 1, y).unwrap();
    rw.replace_operand(stmts[20], 1, x).unwrap();
    verify_derived(rw.stage()).unwrap();
    drop(rw);
    let bytes = serde_json::to_vec(&stage).unwrap();
    let wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        wire["ssas"]["items"][kirin::ir::Id::from(x).raw()]["data"]["uses"]
            .as_array()
            .unwrap()
            .len(),
        x.expect_info(&stage).uses().len()
    );
    assert!(wire.get("positions").is_none());
    // Every build rejects a use site naming a node the stage does not hold.
    let uses = |wire: &mut serde_json::Value| -> serde_json::Value {
        wire["ssas"]["items"][kirin::ir::Id::from(x).raw()]["data"]["uses"].take()
    };
    for bad in [
        serde_json::json!({"StatementOperand": {"stmt": 1_000_000, "index": 1}}),
        serde_json::json!({"DiGraphYield": {"graph": 0, "index": 0}}),
    ] {
        let mut wire = wire.clone();
        let mut list = uses(&mut wire);
        list[70] = bad;
        wire["ssas"]["items"][kirin::ir::Id::from(x).raw()]["data"]["uses"] = list;
        let error = serde_json::from_value::<Stage>(wire).unwrap_err();
        assert!(error.to_string().contains("missing or deleted node"));
    }
    // The cache is a per-stage policy, not IR: it is rebuilt on request.
    let mut restored: Stage = serde_json::from_slice(&bytes).unwrap();
    assert!(!restored.use_positions());
    restored.set_use_positions(true);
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
