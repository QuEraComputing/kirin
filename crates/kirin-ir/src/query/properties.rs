use std::marker::PhantomData;

use crate::{Dialect, GetInfo, Id, ResultValue, SSAKind, SSAValue, StageInfo, Statement};

/// A pass-local column keyed by SSA ID. It borrows the stage, so it cannot
/// outlive an edit. Rebuild after rewriting or remapping IDs.
///
/// A property may be an owned value, a borrow from the dialect, or just
/// `()` for membership. Nothing is added to the stage or its serialized
/// representation.
///
/// ```compile_fail,E0502
/// use kirin_ir::{Dialect, ResultValue, Rewriter, StageInfo};
/// fn cannot_edit<L: Dialect>(s: &mut StageInfo<L>, value: ResultValue) {
///     let table = s.result_properties(|_, _| None::<(ResultValue, ())>);
///     let _rw = Rewriter::new(s);
///     let _ = table.get(value);
/// }
/// ```
pub struct ResultProperties<'a, L: Dialect, T> {
    stage: PhantomData<&'a StageInfo<L>>,
    slots: Vec<Option<T>>,
}

impl<L: Dialect> StageInfo<L> {
    /// Scan every live statement of the stage once, in arena order. See
    /// [`result_properties_of`](Self::result_properties_of) for the callback.
    ///
    /// ```
    /// use kirin_ir::{Dialect, HasResults, StageInfo, SSAValue};
    /// fn has_producer<L: Dialect>(stage: &StageInfo<L>, value: SSAValue) -> bool {
    ///     let producers = stage.result_properties(|stmt, op| op.results().map(move |&r| (r, stmt)));
    ///     producers.get(value).is_some()
    /// }
    /// ```
    pub fn result_properties<'a, T, I>(
        &'a self,
        project: impl FnMut(Statement, &'a L) -> I,
    ) -> ResultProperties<'a, L, T>
    where
        I: IntoIterator<Item = (ResultValue, T)>,
    {
        let mut table = ResultProperties::with_slots(self.ssa_arena().len());
        table.fill(
            self,
            self.statement_arena()
                .iter_with_ids()
                .map(|(stmt, info)| (stmt, info.definition())),
            project,
        );
        table
    }

    /// Scan only the given statements, e.g. those of one block. Collect the
    /// statements yourself: [`Block::statements`](crate::Block::statements)
    /// skips the terminator and nested bodies; walk with
    /// [`Block::first_statement`](crate::Block::first_statement) and
    /// [`Block::next_statement`](crate::Block::next_statement) to include
    /// the terminator.
    ///
    /// The table grows to the largest selected result ID. SSA IDs are
    /// allocated stage-wide, so a scan of late statements can be about as
    /// large as a full-stage table; use a `HashMap` for a sparse selection.
    ///
    /// The callback receives each statement and its operation and returns
    /// zero or more (result, property) pairs: `Some((*result, ()))` on a
    /// selected variant and `None` otherwise, or an iterator for
    /// multi-result operations.
    ///
    /// Emit only results of the visited statement, each at most once. Debug
    /// builds check both and panic on a violation; release builds do not
    /// check. It assumes the stage is valid.
    ///
    /// # Panics
    ///
    /// Panics if a statement is not live in this stage.
    pub fn result_properties_of<'a, T, I>(
        &'a self,
        statements: impl IntoIterator<Item = Statement>,
        project: impl FnMut(Statement, &'a L) -> I,
    ) -> ResultProperties<'a, L, T>
    where
        I: IntoIterator<Item = (ResultValue, T)>,
    {
        let mut table = ResultProperties::with_slots(0);
        table.fill(
            self,
            statements
                .into_iter()
                .map(|stmt| (stmt, stmt.expect_info(self).definition())),
            project,
        );
        table
    }
}

impl<'a, L: Dialect, T> ResultProperties<'a, L, T> {
    fn with_slots(len: usize) -> Self {
        let mut slots = Vec::new();
        slots.resize_with(len, || None);
        Self {
            stage: PhantomData,
            slots,
        }
    }

    fn fill<I>(
        &mut self,
        stage: &'a StageInfo<L>,
        statements: impl Iterator<Item = (Statement, &'a L)>,
        mut project: impl FnMut(Statement, &'a L) -> I,
    ) where
        I: IntoIterator<Item = (ResultValue, T)>,
    {
        for (stmt, op) in statements {
            for (result, property) in project(stmt, op) {
                debug_assert!(
                    matches!(
                        stage.ssa_arena().get(result).and_then(|info| info.as_ref()).map(|info| *info.kind()),
                        Some(SSAKind::Result(owner, _)) if owner == stmt
                    ),
                    "{result:?} is not a result of the visited statement {stmt:?}"
                );
                let index = Id::from(result).raw();
                if index >= self.slots.len() {
                    self.slots.resize_with(index + 1, || None);
                }
                let previous = self.slots[index].replace(property);
                debug_assert!(previous.is_none(), "{result:?} was emitted twice");
            }
        }
    }

    /// Returns `None` for unselected slots and out-of-range IDs. As with
    /// arena queries, use IDs from this stage only. IDs may coincide across stages.
    #[inline]
    pub fn get(&self, value: impl Into<SSAValue>) -> Option<&T> {
        self.slots.get(Id::from(value.into()).raw())?.as_ref()
    }

    /// Selected results and their properties, in ID order.
    pub fn iter(&self) -> impl Iterator<Item = (ResultValue, &T)> {
        self.slots.iter().enumerate().filter_map(|(index, slot)| {
            slot.as_ref()
                .map(|property| (ResultValue::from(Id::from_raw(index)), property))
        })
    }
}
