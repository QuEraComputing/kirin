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
