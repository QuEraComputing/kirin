//! Opt-in diagnostics. Sizes describe this compiler and target. Reserved
//! payload bytes exclude allocator overhead and nested allocations.
#![forbid(unsafe_code)]

use kirin_ir::{
    Arena, BlockInfo, Dialect, Identifier, Item, SSAInfo, StageInfo, StatementInfo, Use,
};
use std::{alloc::Layout, collections::BTreeMap};

/// ABI measurements of a concrete composition, including arena slot wrappers.
/// Use [`Layout::new`] on individual payload types and alternative compositions.
#[derive(Debug, Clone, Copy)]
pub struct IrLayout {
    pub language: Layout,
    pub statement_slot: Layout,
    pub ssa_slot: Layout,
    pub block_slot: Layout,
    pub use_edge: Layout,
}

impl IrLayout {
    pub const fn of<L: Dialect>() -> Self {
        Self {
            language: Layout::new::<L>(),
            statement_slot: Layout::new::<Item<StatementInfo<L>>>(),
            ssa_slot: Layout::new::<Item<Option<SSAInfo<L>>>>(),
            block_slot: Layout::new::<Item<BlockInfo<L>>>(),
            use_edge: Layout::new::<Use>(),
        }
    }
}

/// Counts use arena positions, so deleted slots still occupy space.
#[derive(Debug, Clone, Copy)]
pub struct Slots {
    pub live: usize,
    pub deleted: usize,
    pub spare: usize,
    pub slot: Layout,
}

impl Slots {
    pub fn measure<I: Identifier, T>(arena: &Arena<I, T>) -> Self {
        Self::with_live(arena, arena.iter().count())
    }

    fn with_live<I: Identifier, T>(arena: &Arena<I, T>, live: usize) -> Self {
        Self {
            live,
            deleted: arena.len() - live,
            spare: arena.capacity() - arena.len(),
            slot: Layout::new::<Item<T>>(),
        }
    }

    /// Space reserved for the arena's contiguous slots, including unused capacity.
    pub fn reserved_bytes(self) -> usize {
        (self.live + self.deleted + self.spare) * self.slot.size()
    }
}

/// A snapshot of two arenas. Variant keys come from the caller, so a language
/// can group statements by wrapper, inner opcode, or any other classification.
#[derive(Debug)]
pub struct StageReport<K> {
    pub statements: Slots,
    pub variants: BTreeMap<K, usize>,
    pub ssa: Slots,
    /// Live SSA slots without metadata after unchecked finalization.
    pub unresolved: usize,
    pub uses: usize,
    /// Number of live use lists backed by an external allocation.
    pub spilled_lists: usize,
    /// Sum of external use-list capacities in bytes. Inline edges are already
    /// included in the SSA slots. Deleted slots' nested buffers are excluded.
    pub spilled_bytes: usize,
}

impl<K: Ord> StageReport<K> {
    pub fn measure<L: Dialect>(stage: &StageInfo<L>, mut key: impl FnMut(&L) -> K) -> Self {
        let mut variants = BTreeMap::new();
        for stmt in stage.statement_arena().iter() {
            *variants.entry(key(stmt.definition())).or_default() += 1;
        }
        let statements = Slots::with_live(stage.statement_arena(), variants.values().sum());
        let mut unresolved = 0;
        let mut uses = 0;
        let mut spilled_lists = 0;
        let mut spilled_bytes = 0;
        let mut live = 0;
        for slot in stage.ssa_arena().iter() {
            live += 1;
            let Some(info) = slot.as_ref() else {
                unresolved += 1;
                continue;
            };
            let list = info.uses();
            uses += list.len();
            if list.spilled() {
                spilled_lists += 1;
                spilled_bytes += list.capacity() * size_of::<Use>();
            }
        }
        Self {
            statements,
            variants,
            ssa: Slots::with_live(stage.ssa_arena(), live),
            unresolved,
            uses,
            spilled_lists,
            spilled_bytes,
        }
    }
}
