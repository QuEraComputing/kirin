use super::BuilderStageInfo;
use crate::{BuilderSSAKind, Dialect, Placeholder, ResolutionInfo, ResultValue};

impl<L: Dialect> BuilderStageInfo<L> {
    /// Allocate the named results of one statement before its definition exists.
    ///
    /// Use the returned values once, in order, as the full result list of
    /// a definition passed to [`statement`](Self::statement). The statement
    /// builder resolves their owner. Each type starts at [`Placeholder::placeholder`].
    /// Names label fresh SSA values, even when another scope uses the same names.
    pub fn named_results(
        &mut self,
        names: impl IntoIterator<Item = impl Into<String>>,
    ) -> Vec<ResultValue>
    where
        L::Type: Placeholder,
    {
        names
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                self.ssa()
                    .name(name)
                    .ty(L::Type::placeholder())
                    .kind(BuilderSSAKind::Unresolved(ResolutionInfo::Result(index)))
                    .new()
                    .into()
            })
            .collect()
    }
}
