use crate::{Dialect, Id, ResultValue, SSAValue, StageInfo};

/// A pass-local column keyed by SSA ID. It borrows the stage, so it cannot
/// outlive an edit. Rebuild after rewriting or remapping IDs.
///
/// A property may be an owned value, a borrow from the dialect, or just
/// `()` for membership. Storage is one `Option<T>` per SSA slot, including
/// holes. Nothing is added to the stage or its serialized representation.
///
/// ```compile_fail,E0502
/// use kirin_ir::{Dialect, ResultValue, Rewriter, StageInfo};
/// fn cannot_edit<L: Dialect>(s: &mut StageInfo<L>, value: ResultValue) {
///     let table = s.result_properties(|_| None::<(ResultValue, ())>);
///     let _rw = Rewriter::new(s);
///     let _ = table.get(value);
/// }
/// ```
pub struct ResultProperties<'a, L: Dialect, T> {
    stage: &'a StageInfo<L>,
    slots: Box<[Option<T>]>,
}

impl<L: Dialect> StageInfo<L> {
    /// Scan live statements once in arena order. Return zero or more
    /// (result, property) pairs per operation, e.g. `Some((*result, ()))`
    /// on a selected variant and `None` otherwise. Multi-result operations
    /// can return an iterator. The last assignment to a slot wins.
    ///
    /// Emit only results of the visited operation in this stage. This is
    /// a projection of typed fields. It assumes the stage is valid.
    ///
    /// # Panics
    ///
    /// Panics if the callback returns an ID outside the stage's SSA arena.
    ///
    /// ```
    /// use kirin_ir::{Dialect, HasResults, StageInfo, SSAValue};
    /// fn has_producer<L: Dialect>(stage: &StageInfo<L>, value: SSAValue) -> bool {
    ///     let producers = stage.result_properties(|op| op.results().map(move |&r| (r, op)));
    ///     producers.get(value).is_some()
    /// }
    /// ```
    pub fn result_properties<'a, T, I>(
        &'a self,
        mut project: impl FnMut(&'a L) -> I,
    ) -> ResultProperties<'a, L, T>
    where
        I: IntoIterator<Item = (ResultValue, T)>,
    {
        let mut slots: Box<[_]> = std::iter::repeat_with(|| None)
            .take(self.ssas.len())
            .collect();
        for item in self.statement_arena().iter() {
            for (result, property) in project(item.definition()) {
                slots[Id::from(result).raw()] = Some(property);
            }
        }
        ResultProperties { stage: self, slots }
    }
}

impl<'a, L: Dialect, T> ResultProperties<'a, L, T> {
    /// The stage that owns the IDs in this table.
    pub fn stage(&self) -> &'a StageInfo<L> {
        self.stage
    }

    /// Returns `None` for unselected slots and out-of-range IDs. As with
    /// arena queries, use IDs from this stage only. IDs may coincide across stages.
    #[inline]
    pub fn get(&self, value: impl Into<SSAValue>) -> Option<&T> {
        self.slots.get(Id::from(value.into()).raw())?.as_ref()
    }

    /// Array payload in bytes, excluding allocator overhead and storage owned by T.
    pub fn storage_bytes(&self) -> usize {
        std::mem::size_of_val(&*self.slots)
    }
}
