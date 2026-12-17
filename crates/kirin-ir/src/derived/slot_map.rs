//! A map over an arena's slots from some base on, which mirrors collect
//! into.

use std::marker::PhantomData;

use crate::arena::{Arena, Id, Identifier};

/// A map from an arena id to a value, covering the arena's slots from `base`
/// on.
///
/// Used to collect the mirrors [`SSAInfo::uses`](crate::SSAInfo) and
/// [`BlockInfo::predecessors`](crate::BlockInfo) in one place.
/// The `I` parameter ensures through the type system that a `Block` cannot be
/// used to index an `SSAValue` map, and vice versa.
pub(super) struct SlotMap<I: Identifier, T> {
    base: usize,
    slots: Vec<T>,
    marker: PhantomData<I>,
}

impl<I: Identifier, T: Clone + Default> SlotMap<I, T> {
    /// An empty map for the slots `base..end`.
    pub(super) fn covering(base: usize, end: usize) -> Self {
        Self {
            base,
            slots: vec![T::default(); end - base],
            marker: PhantomData,
        }
    }

    /// An empty map for the slots of `source` from `base` on, tombstones
    /// included, so an id indexes both the source Arena and this SlotMap
    /// identically.
    pub(super) fn since<U>(source: &Arena<I, U>, base: usize) -> Self {
        Self::covering(base, source.len())
    }

    /// An empty map over the same slots as `other`.
    pub(super) fn like<U>(other: &SlotMap<I, U>) -> Self {
        Self::covering(other.base, other.base + other.slots.len())
    }
}

impl<I: Identifier, T> SlotMap<I, T> {
    pub(super) fn get(&self, id: I) -> Option<&T> {
        let slot: Id = id.into();
        self.slots.get(slot.raw().checked_sub(self.base)?)
    }

    pub(super) fn get_mut(&mut self, id: I) -> Option<&mut T> {
        let slot: Id = id.into();
        self.slots.get_mut(slot.raw().checked_sub(self.base)?)
    }

    pub(super) fn into_iter(self) -> std::vec::IntoIter<T> {
        self.slots.into_iter()
    }

    /// Iterate `(id, &value)` over every covered slot, tombstones included.
    ///
    /// [`SlotMap::into_iter`] drops the id, but a caller that walks containers
    /// needs to know which one each entry belongs to.
    pub(super) fn iter(&self) -> impl Iterator<Item = (I, &T)> {
        self.slots
            .iter()
            .enumerate()
            .map(|(raw, value)| (I::from(Id::from_allocated(self.base + raw)), value))
    }

    /// The first covered slot.
    pub(super) fn base(&self) -> usize {
        self.base
    }

    pub(super) fn len(&self) -> usize {
        self.slots.len()
    }
}
