/// A session cannot take the builder it is lent: the `Builder` handle has no
/// `Default`, so the frames that undo a failed session stay in place.
use kirin::ir::StageInfo;
use kirin_test_languages::SimpleLanguage;

fn main() {
    let mut stage: StageInfo<SimpleLanguage> = StageInfo::default();
    let _ = stage.with_builder(|b| {
        let _taken = std::mem::take(b);
    });
}
