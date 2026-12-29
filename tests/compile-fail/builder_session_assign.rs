/// A session cannot assign over the builder it is lent: the `Builder` handle
/// is not a `BuilderStageInfo`, and gives out no `&mut BuilderStageInfo`.
use kirin::ir::{BuilderStageInfo, StageInfo};
use kirin_test_languages::SimpleLanguage;

fn main() {
    let mut stage: StageInfo<SimpleLanguage> = StageInfo::default();
    let _ = stage.with_builder(|b| {
        *b = BuilderStageInfo::default();
    });
}
