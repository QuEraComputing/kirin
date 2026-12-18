//! Undoing what a builder session did to an arena.
//!
//! A *frame* is opened when a session (or a savepoint inside one) begins. It
//! remembers the arena's length and, the first time a slot that existed when
//! it began is mutably borrowed, that slot's value. Rolling the frame back
//! truncates the arena to its length and restores those values; committing
//! it hands the values it recorded to the frame beneath, which may still be
//! rolled back. Both cost what the frame did, not the size of the arena.

use rustc_hash::FxHashMap;

use super::data::Arena;
use super::id::Identifier;
use super::item::Item;

/// One open frame of an [`Arena`].
#[derive(Debug)]
pub(crate) struct Frame<T> {
    /// The arena's length when the frame began: the slots from here on were
    /// allocated inside it.
    base: usize,
    /// The arena's seal when the frame began.
    sealed: usize,
    written: bool,
    derivation: u64,
    /// The value each older slot had when the frame began, recorded the
    /// first time the frame borrows it mutably.
    prior: FxHashMap<usize, Item<T>>,
    /// Clones a slot. Kept here so that recording needs no `T: Clone` bound
    /// on every mutable accessor.
    clone: fn(&Item<T>) -> Item<T>,
}

impl<I: Identifier, T> Arena<I, T> {
    /// Open a frame.
    pub(crate) fn begin_frame(&mut self)
    where
        T: Clone,
    {
        self.frames.push(Frame {
            base: self.items.len(),
            sealed: self.sealed,
            written: self.written,
            derivation: self.derivation,
            prior: FxHashMap::default(),
            clone: Item::<T>::clone,
        });
    }

    /// Where the innermost open frame began, if one is open.
    pub(crate) fn frame_base(&self) -> Option<usize> {
        self.frames.last().map(|frame| frame.base)
    }

    /// Record slot `raw`'s value before it is mutably borrowed, if the
    /// innermost frame has not already.
    pub(super) fn record(&mut self, raw: usize) {
        if let Some(frame) = self.frames.last_mut()
            && raw < frame.base
        {
            let clone = frame.clone;
            let items = &self.items;
            frame.prior.entry(raw).or_insert_with(|| clone(&items[raw]));
        }
    }

    /// Record every slot older than the innermost frame, before all of them
    /// are mutably borrowed at once.
    pub(super) fn record_all(&mut self) {
        let Some(base) = self.frame_base() else {
            return;
        };
        for raw in 0..base {
            self.record(raw);
        }
    }

    /// Close the innermost frame, undoing everything done since it began:
    /// slots it allocated are removed and slots it changed are restored, as
    /// is the seal. Does nothing if no frame is open.
    pub(crate) fn rollback_frame(&mut self) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        self.items.truncate(frame.base);
        for (raw, item) in frame.prior {
            self.items[raw] = item;
        }
        self.sealed = frame.sealed;
        self.written = frame.written;
        self.derivation = frame.derivation;
    }

    /// Close the innermost frame, keeping what was done since it began. The
    /// frame beneath, if any, takes over the values it recorded for slots
    /// older than itself, so rolling it back still restores them.
    pub(crate) fn commit_frame(&mut self) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        if let Some(parent) = self.frames.last_mut() {
            for (raw, item) in frame.prior {
                if raw < parent.base {
                    parent.prior.entry(raw).or_insert(item);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::id::Id;
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    struct TestId(Id);

    impl From<Id> for TestId {
        fn from(id: Id) -> Self {
            TestId(id)
        }
    }

    impl From<TestId> for Id {
        fn from(id: TestId) -> Self {
            id.0
        }
    }

    impl Identifier for TestId {}

    fn values(arena: &Arena<TestId, i32>) -> Vec<(bool, i32)> {
        arena.items.iter().map(|i| (i.deleted, i.data)).collect()
    }

    #[test]
    fn rollback_restores_older_slots_and_drops_new_ones() {
        let mut arena: Arena<TestId, i32> = Arena::default();
        let a = arena.alloc(1);
        let b = arena.alloc(2);
        let before = values(&arena);
        arena.begin_frame();
        **arena.get_mut(a).unwrap() = 10;
        **arena.get_mut(a).unwrap() = 11;
        assert!(arena.delete(b));
        let _ = arena.alloc(3);
        arena.rollback_frame();
        assert_eq!(values(&arena), before);
        assert_eq!(arena.next_id(), TestId(Id::from_raw(2)));
    }

    #[test]
    fn a_committed_inner_frame_is_undone_with_the_outer_one() {
        let mut arena: Arena<TestId, i32> = Arena::default();
        let a = arena.alloc(1);
        let before = values(&arena);
        arena.begin_frame();
        let b = arena.alloc(2);
        arena.begin_frame();
        **arena.get_mut(a).unwrap() = 10;
        **arena.get_mut(b).unwrap() = 20;
        arena.commit_frame();
        assert_eq!(values(&arena), vec![(false, 10), (false, 20)]);
        arena.rollback_frame();
        assert_eq!(values(&arena), before);
    }

    #[test]
    fn a_rolled_back_inner_frame_keeps_the_outer_frames_work() {
        let mut arena: Arena<TestId, i32> = Arena::default();
        let a = arena.alloc(1);
        arena.begin_frame();
        **arena.get_mut(a).unwrap() = 10;
        let b = arena.alloc(2);
        arena.begin_frame();
        **arena.get_mut(a).unwrap() = 100;
        **arena.get_mut(b).unwrap() = 200;
        let _ = arena.alloc(3);
        arena.rollback_frame();
        assert_eq!(values(&arena), vec![(false, 10), (false, 2)]);
        arena.commit_frame();
        assert_eq!(values(&arena), vec![(false, 10), (false, 2)]);
    }

    #[test]
    fn rollback_restores_the_seal() {
        let mut arena: Arena<TestId, i32> = Arena::default();
        let a = arena.alloc(1);
        arena.seal(7);
        arena.begin_frame();
        **arena.get_mut(a).unwrap() = 10;
        assert_eq!(arena.unwritten_sealed(), None);
        arena.rollback_frame();
        assert_eq!(arena.unwritten_sealed(), Some(1));
        assert_eq!(arena.derivation(), 7);
    }

    #[test]
    fn a_clone_carries_no_open_frame() {
        let mut arena: Arena<TestId, i32> = Arena::default();
        let a = arena.alloc(1);
        arena.seal(7);
        arena.begin_frame();
        let _ = arena.alloc(2);
        let mut copy = arena.clone();
        assert_eq!(copy.frame_base(), None);
        assert_eq!(copy.derivation(), 7);
        **copy.get_mut(a).unwrap() = 10;
        copy.rollback_frame();
        assert_eq!(values(&copy), vec![(false, 10), (false, 2)]);
    }
}
