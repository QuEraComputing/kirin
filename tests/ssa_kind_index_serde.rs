#![cfg(feature = "serde")]
// The `unstable-ssa-kind-index` feature comes from the kirin-ir dev-dependency.

use kirin::ir::{BuilderStageInfo, GetInfo, StageInfo, verify_derived};
use kirin_arith::ArithType;
use kirin_test_languages::ArithFunctionLanguage;

#[test]
fn index_is_transient_and_rebuilt_from_the_deserialized_stage() {
    let mut builder = BuilderStageInfo::<ArithFunctionLanguage>::default();
    let block = builder.block().argument(ArithType::I64).new();
    let stage = builder.finalize().unwrap();
    let arg = block.expect_info(&stage).arguments()[0];
    let original = serde_json::to_vec(&stage).unwrap();
    let index = stage.ssa_kind_index();
    assert_eq!(serde_json::to_vec(index.stage()).unwrap(), original);
    let restored: StageInfo<ArithFunctionLanguage> = serde_json::from_slice(&original).unwrap();
    let rebuilt = restored.ssa_kind_index();
    assert_eq!(rebuilt.get(arg), Some(*arg.expect_info(&restored).kind()));
    assert_eq!(index.get(arg), rebuilt.get(arg));
    verify_derived(&restored).unwrap();
}
