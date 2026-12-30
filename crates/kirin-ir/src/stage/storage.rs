use smallvec::{Array, SmallVec};

use super::{StageArenas, StageInfo};
use crate::{Arena, BuilderSSAInfo, BuilderStageInfo, Dialect, SSAInfo, SSARef, SSAValue};

/// Storage held by one family of a stage's variable-length lists, for
/// diagnostics. How the lists are stored is private to kirin-ir; this summary
/// is what it promises to report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ListStorage {
    /// Elements in live lists.
    pub len: usize,
    /// Live lists whose elements need storage outside their owner's slot.
    pub spilled: usize,
    /// Bytes reserved outside the owners' slots for live lists, excluding
    /// allocator overhead.
    pub heap_bytes: usize,
}

impl ListStorage {
    fn record<A: Array>(&mut self, list: &SmallVec<A>) {
        self.len += list.len();
        if list.spilled() {
            self.spilled += 1;
            self.heap_bytes += list.capacity() * size_of::<A::Item>();
        }
    }

    fn scan<'a, A: Array + 'a>(lists: impl IntoIterator<Item = &'a SmallVec<A>>) -> Self {
        let mut storage = Self::default();
        for list in lists {
            storage.record(list);
        }
        storage
    }
}

impl<L: Dialect> StageArenas<L> {
    /// Storage of the live blocks' predecessor lists.
    pub fn predecessor_storage(&self) -> ListStorage {
        ListStorage::scan(self.blocks.iter().map(|block| &block.predecessors))
    }
}

impl<L: Dialect> StageInfo<L> {
    /// Storage of the live SSA values' use lists.
    pub fn use_storage(&self) -> ListStorage {
        ListStorage::scan(
            self.ssas
                .iter()
                .filter_map(|slot| slot.as_ref())
                .map(|info| &info.uses),
        )
    }
}

impl<L: Dialect> BuilderStageInfo<L> {
    /// Storage of the live SSA values' use lists.
    pub fn use_storage(&self) -> ListStorage {
        ListStorage::scan(self.ssas.iter().map(|info| match info {
            SSARef::Finished(info) => info.uses(),
            SSARef::New(info) => info.uses(),
        }))
    }

    /// The arena of the SSA values the stage had when the builder borrowed
    /// it, for diagnostics.
    pub fn stage_ssa_arena(&self) -> &Arena<SSAValue, Option<SSAInfo<L>>> {
        self.ssas.finished()
    }

    /// The arena of the SSA values the builder created, numbered after
    /// [`stage_ssa_arena`](Self::stage_ssa_arena)'s, for diagnostics.
    pub fn new_ssa_arena(&self) -> &Arena<SSAValue, BuilderSSAInfo<L>> {
        self.ssas.layer()
    }
}
