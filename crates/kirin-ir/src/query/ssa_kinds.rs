use crate::{Dialect, Id, SSAKind, SSAValue, StageInfo};

/// A read-only index for repeated SSA kind lookups within one stage.
///
/// The index owns a dense copy of the kinds, leaving names, types, and use
/// lists in the stage. Its shared borrow prevents edits while queries are
/// still using it. Build a new index after a rewrite or ID remapping.
///
/// Count statement results among a sequence of inputs.
/// ```
/// use kirin_ir::{Dialect, SSAKind, SSAValue, StageInfo};
/// fn count_results<L: Dialect>(stage: &StageInfo<L>, inputs: &[SSAValue]) -> usize {
///     let kinds = stage.ssa_kind_index();
///     inputs.iter().filter(|&&value| matches!(kinds.get(value), Some(SSAKind::Result(..)))).count()
/// }
/// ```
/// A query cannot span a mutation.
/// ```compile_fail,E0502
/// use kirin_ir::{Dialect, Rewriter, SSAValue, StageInfo};
/// fn stale<L: Dialect>(stage: &mut StageInfo<L>, value: SSAValue) {
///     let kinds = stage.ssa_kind_index();
///     let rw = Rewriter::new(stage);
///     let _ = kinds.get(value);
/// }
/// ```
pub struct SSAKindIndex<'a, L: Dialect> {
    stage: &'a StageInfo<L>,
    slots: Box<[Option<SSAKind>]>,
}

impl<L: Dialect> StageInfo<L> {
    /// Collect the SSA kinds for repeated, read-only definition queries.
    ///
    /// Construction takes linear time and adds one `Option<SSAKind>` per
    /// arena slot, including holes. Use ordinary `get_info` for occasional
    /// lookups or when the pass already needs the other SSA metadata.
    pub fn ssa_kind_index(&self) -> SSAKindIndex<'_, L> {
        // Preserve slot positions. Arena::iter() would skip tombstones and
        // shift every subsequent ID. Unchecked finalization can leave a
        // live slot with no SSAInfo, which also has no queryable kind.
        let slots = self
            .ssas
            .items
            .iter()
            .map(|slot| {
                if slot.deleted() {
                    None
                } else {
                    slot.as_ref().map(|info| *info.kind())
                }
            })
            .collect();
        SSAKindIndex { stage: self, slots }
    }
}

impl<'a, L: Dialect> SSAKindIndex<'a, L> {
    /// The source stage, for resolving returned statement, block and port IDs.
    pub fn stage(&self) -> &'a StageInfo<L> {
        self.stage
    }

    /// Look up a value from the source stage. Missing and deleted slots return
    /// `None`. As with arena lookups, IDs from different stages may coincide.
    #[inline]
    pub fn get(&self, value: impl Into<SSAValue>) -> Option<&SSAKind> {
        let value = value.into();
        self.slots.get(Id::from(value).raw())?.as_ref()
    }

    /// Heap payload of the dense array, excluding allocator overhead.
    pub fn storage_bytes(&self) -> usize {
        std::mem::size_of_val(&*self.slots)
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::dialect::{TestLang, TestType};
    use crate::{Block, Id, SSAInfo, SSAKind, StageInfo};

    #[test]
    fn indexes_arena_positions_after_compaction() {
        let mut stage = StageInfo::<TestLang>::default();
        let kind = SSAKind::BlockArgument(Block::from(Id(0)), 0);
        // Deletion leaves the old payload in place until compaction.
        let dead = stage
            .ssas
            .alloc_with_id(|id| Some(SSAInfo::new(id, None, TestType::I32, kind)));
        let live = stage
            .ssas
            .alloc_with_id(|id| Some(SSAInfo::new(id, None, TestType::I32, kind)));
        assert!(stage.ssas.delete(dead));
        let kinds = stage.ssa_kind_index();
        assert_eq!(kinds.get(dead), None);
        assert_eq!(kinds.get(live), Some(&kind));
        let map = stage.ssas.gc();
        let moved = map.get(live).unwrap();
        stage.ssas.get_mut(moved).unwrap().data.as_mut().unwrap().id = moved;
        let kinds = stage.ssa_kind_index();
        assert_eq!(kinds.get(moved), Some(&kind));
        assert_eq!(kinds.get(live), None);
    }
}
