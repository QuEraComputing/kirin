use kirin_ir::{Arena, Identifier, Item};
use std::alloc::Layout;

/// Counts use arena positions, so deleted slots still occupy space.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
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

    pub(crate) fn with_live<I: Identifier, T>(arena: &Arena<I, T>, live: usize) -> Self {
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

/// Live inline-capacity lists that moved their elements to a separate
/// allocation. Inline elements are already counted in their owner's slot.
/// Buffers retained by deleted slots are excluded.
#[derive(Debug, Clone, Copy, Default)]
#[non_exhaustive]
pub struct Spills {
    /// Number of live lists backed by an external allocation.
    pub lists: usize,
    /// Sum of those lists' external capacities in bytes.
    pub bytes: usize,
}

impl Spills {
    pub(crate) fn record<T>(&mut self, spilled: bool, capacity: usize) {
        if spilled {
            self.lists += 1;
            self.bytes += capacity * size_of::<T>();
        }
    }
}
