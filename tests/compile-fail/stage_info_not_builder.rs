/// Passing `&mut StageInfo` to a derive-generated builder function should
/// produce a helpful error pointing users to `with_builder()`.
use kirin::ir::{SSAValue, StageInfo, TestSSAValue};
use kirin_test_languages::SimpleLanguage;

fn main() {
    let mut stage: StageInfo<SimpleLanguage> = StageInfo::default();
    let ssa: SSAValue = TestSSAValue(0).into();
    SimpleLanguage::op_add(&mut stage, ssa, ssa);
}
