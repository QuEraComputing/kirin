/// A builder session must not replace or swap out the stage's arenas or
/// symbol table: the frames that undo a failed session live inside them, so
/// the builder gives no `&mut` access to either.
use kirin::ir::{InternTable, StageArenas, StageInfo};
use kirin_test_languages::SimpleLanguage;

fn main() {
    let mut stage: StageInfo<SimpleLanguage> = StageInfo::default();
    let mut other: StageInfo<SimpleLanguage> = StageInfo::default();
    let _ = stage.with_builder(|b| {
        let _taken: StageArenas<SimpleLanguage> = std::mem::take(&mut ***b);
        std::mem::swap(&mut ***b, &mut *other);
        *b.symbol_table_mut() = InternTable::default();
    });
}
