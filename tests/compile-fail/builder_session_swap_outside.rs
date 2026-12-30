/// A session cannot swap its builder with one made outside it, whether as
/// the owned builder or as a handle to it.
use kirin::ir::{BuilderStageInfo, StageInfo};
use kirin_test_languages::SimpleLanguage;

fn main() {
    let mut stage: StageInfo<SimpleLanguage> = StageInfo::default();
    let mut outside: BuilderStageInfo<SimpleLanguage> = BuilderStageInfo::default();
    let _ = stage.with_builder(|b| {
        std::mem::swap(&mut **b, &mut outside);
        let mut handle = outside.builder();
        std::mem::swap(b, &mut handle);
    });
}
