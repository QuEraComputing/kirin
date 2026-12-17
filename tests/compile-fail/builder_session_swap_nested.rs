/// Two sessions, one nested in the other on another stage, cannot swap the
/// builders they are lent: each handle borrows its own session's builder.
use kirin::ir::StageInfo;
use kirin_test_languages::SimpleLanguage;

fn main() {
    let mut first: StageInfo<SimpleLanguage> = StageInfo::default();
    let mut second: StageInfo<SimpleLanguage> = StageInfo::default();
    let _ = first.with_builder(|a| {
        let _ = second.with_builder(|b| std::mem::swap(a, b));
    });
}
