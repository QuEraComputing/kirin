use super::id::{Id, Identifier};
use super::item::Item;
use super::journal::Frame;

#[derive(Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(bound(
        serialize = "T: serde::Serialize",
        deserialize = "T: serde::Deserialize<'de>"
    ))
)]
pub struct Arena<I: Identifier, T> {
    #[cfg_attr(feature = "serde", serde(deserialize_with = "deserialize_items"))]
    pub(crate) items: Vec<Item<T>>,
    /// The slots below this are sealed: the stage's derived metadata covers
    /// them, so they need not be derived again until one changes. See
    /// [`seal`](Self::seal).
    #[cfg_attr(feature = "serde", serde(skip))]
    pub(super) sealed: usize,
    /// Whether a sealed slot has been mutably borrowed since the last seal,
    /// other than through [`get_mut_unmirrored`](Self::get_mut_unmirrored).
    #[cfg_attr(feature = "serde", serde(skip))]
    pub(super) written: bool,
    /// The derivation that last sealed the arena. One derivation stamps the
    /// same process-unique number on every arena it seals, so arenas that
    /// carry different numbers were sealed by different derivations and
    /// their seals cannot be trusted together. Zero if never sealed.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub(super) derivation: u64,
    /// The open builder-session frames, innermost last, which can undo what
    /// was done since each began. See [`begin_frame`](Self::begin_frame).
    /// A clone does not carry them.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub(super) frames: Vec<Frame<T>>,
    marker: std::marker::PhantomData<I>,
}

#[cfg(feature = "serde")]
fn deserialize_items<'de, T: serde::Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Item<T>>, D::Error> {
    let items = <Vec<Item<T>> as serde::Deserialize>::deserialize(deserializer)?;
    if items.len() > Id::MAX_SLOTS {
        return Err(serde::de::Error::custom("too many arena slots"));
    }
    Ok(items)
}

/// A copy of the arena as it is now: its items, seal and derivation, but
/// none of the open frames. The copy is a separate arena that no session has
/// begun on, so nothing done before the copy can be undone on it.
impl<I: Identifier, T: Clone> Clone for Arena<I, T> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            sealed: self.sealed,
            written: self.written,
            derivation: self.derivation,
            frames: Vec::new(),
            marker: std::marker::PhantomData,
        }
    }
}

impl<I: Identifier, T> Default for Arena<I, T> {
    fn default() -> Self {
        Self::from_items(Vec::new())
    }
}

impl<I: Identifier, T> Arena<I, T> {
    fn from_items(items: Vec<Item<T>>) -> Self {
        Self {
            items,
            sealed: 0,
            written: false,
            derivation: 0,
            frames: Vec::new(),
            marker: std::marker::PhantomData,
        }
    }

    /// Seal every slot allocated so far: the stage's derived metadata, from
    /// the derivation numbered `derivation`, now covers them. Any later
    /// mutable borrow of a sealed slot is recorded, so derivation can tell
    /// whether only slots allocated since need it.
    pub(crate) fn seal(&mut self, derivation: u64) {
        self.sealed = self.items.len();
        self.written = false;
        self.derivation = derivation;
    }

    /// The derivation that last sealed the arena, zero if none.
    pub(crate) fn derivation(&self) -> u64 {
        self.derivation
    }

    /// The number of sealed slots, or `None` if a sealed slot has been
    /// mutably borrowed since the last [`seal`](Self::seal).
    pub(crate) fn unwritten_sealed(&self) -> Option<usize> {
        (!self.written).then_some(self.sealed)
    }

    /// The next slot. Panics if all `u32::MAX` slots have been allocated,
    /// including deleted slots.
    pub fn next_id(&self) -> I {
        I::from(Id::from_raw(self.items.len()))
    }

    /// The slot that the next allocation would use, or `None` once the arena
    /// holds [`Id::MAX_SLOTS`] slots. Deleted slots still count.
    pub fn try_next_id(&self) -> Option<I> {
        Id::try_from_raw(self.items.len()).map(I::from)
    }

    /// Returns the total number of slots (including deleted tombstones).
    /// Use `iter()` to get only live items.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Allocate a new item in the arena and return its identifier.
    /// Panics on ID exhaustion, as in [`Self::next_id`].
    #[must_use]
    pub fn alloc(&mut self, item: T) -> I {
        let id = self.next_id();
        self.items.push(Item::new(item));
        id
    }

    /// Append items after the last slot, keeping their deletion flags. An
    /// empty arena takes the vector over rather than copying it.
    pub(crate) fn append(&mut self, mut items: Vec<Item<T>>) {
        assert!(
            items.len() <= Id::MAX_SLOTS - self.len(),
            "too many arena slots"
        );
        if self.items.is_empty() {
            self.items = items;
        } else {
            self.items.append(&mut items);
        }
    }

    /// Allocate a new item, or return `None` without inserting it once the
    /// arena is full. For arenas whose allocation count is driven by a
    /// long-running computation rather than by IR size, where running out of
    /// slots must surface as an error instead of a panic.
    #[must_use]
    pub fn try_alloc(&mut self, item: T) -> Option<I> {
        let id = self.try_next_id()?;
        self.items.push(Item::new(item));
        Some(id)
    }

    /// Construct an item with its assigned identifier. Panics before calling
    /// `f` on ID exhaustion, as in [`Self::next_id`].
    #[must_use]
    pub fn alloc_with_id(&mut self, f: impl FnOnce(I) -> T) -> I {
        let id = self.next_id();
        let item = f(id);
        self.items.push(Item::new(item));
        id
    }

    /// Get a live item. Returns `None` for a deleted tombstone as well as for
    /// an id this arena never allocated.
    pub fn get(&self, id: impl Into<I>) -> Option<&Item<T>> {
        self.items
            .get(id.into().into().raw())
            .filter(|arena_item| !arena_item.deleted)
    }

    /// Mutable counterpart of [`get`](Self::get): live items only.
    pub fn get_mut(&mut self, id: impl Into<I>) -> Option<&mut Item<T>> {
        let raw = id.into().into().raw();
        if self
            .items
            .get(raw)
            .is_none_or(|arena_item| arena_item.deleted)
        {
            return None;
        }
        self.written |= raw < self.sealed;
        self.record(raw);
        Some(&mut self.items[raw])
    }

    /// [`get_mut`](Self::get_mut) for a write that no derived mirror reads,
    /// so a sealed slot stays unwritten for derivation. The write is still
    /// recorded, so a failed session undoes it.
    ///
    /// The caller must change only what derivation ignores: a statement's
    /// module membership (a `None` or `Module` parent and the `prev`/`next`
    /// links of a module member).
    pub(crate) fn get_mut_unmirrored(&mut self, id: impl Into<I>) -> Option<&mut Item<T>> {
        let raw = id.into().into().raw();
        if self
            .items
            .get(raw)
            .is_none_or(|arena_item| arena_item.deleted)
        {
            return None;
        }
        self.record(raw);
        Some(&mut self.items[raw])
    }

    /// [`get_mut_unmirrored`](Self::get_mut_unmirrored) for a caller that
    /// learns only later whether its write reaches a mirror. Also returns
    /// the arena's write mark if the slot is sealed: the caller sets it to
    /// `true` before a write that a mirror reads.
    pub(crate) fn get_mut_with_mark(
        &mut self,
        id: impl Into<I>,
    ) -> Option<(&mut Item<T>, Option<&mut bool>)> {
        let raw = id.into().into().raw();
        if self
            .items
            .get(raw)
            .is_none_or(|arena_item| arena_item.deleted)
        {
            return None;
        }
        self.record(raw);
        let mark = (raw < self.sealed).then_some(&mut self.written);
        Some((&mut self.items[raw], mark))
    }

    #[must_use]
    pub fn delete(&mut self, id: impl Into<I>) -> bool {
        let Some(arena_item) = self.get_mut(id) else {
            return false;
        };
        arena_item.deleted = true;
        true
    }

    pub fn iter(&self) -> impl Iterator<Item = &Item<T>> {
        self.items.iter().filter(|arena_item| !arena_item.deleted)
    }

    /// Live items with their identifiers, in slot order.
    ///
    /// Every slot was allocated through [`Self::next_id`], which checked the
    /// slot bound, so the identifiers are rebuilt without checking it again.
    pub(crate) fn enumerate(&self) -> impl Iterator<Item = (I, &Item<T>)> {
        self.enumerate_since(0)
    }

    /// Live items with their identifiers from slot `start` on, in slot order.
    pub(crate) fn enumerate_since(&self, start: usize) -> impl Iterator<Item = (I, &Item<T>)> {
        self.items
            .iter()
            .enumerate()
            .skip(start)
            .filter(|(_, arena_item)| !arena_item.deleted)
            .map(|(raw, arena_item)| (I::from(Id::from_allocated(raw)), arena_item))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Item<T>> {
        self.written |= self.sealed > 0;
        self.record_all();
        self.items
            .iter_mut()
            .filter(|arena_item| !arena_item.deleted)
    }

    /// Map all live items, skipping deleted tombstones.
    /// Returns a new arena preserving layout and indices.
    /// Deleted items are preserved as deleted tombstones with default data.
    pub fn try_map_live<U: Default, E>(
        self,
        mut f: impl FnMut(T) -> Result<U, E>,
    ) -> Result<Arena<I, U>, E> {
        let items = self
            .items
            .into_iter()
            .map(|item| {
                if item.deleted {
                    Ok(Item {
                        deleted: true,
                        data: U::default(),
                    })
                } else {
                    Ok(Item {
                        deleted: false,
                        data: f(item.data)?,
                    })
                }
            })
            .collect::<Result<Vec<_>, E>>()?;
        Ok(Arena::from_items(items))
    }

    /// Fallibly map all live items, using an `Option`-based tombstone for deleted items.
    /// Deleted items become `None` tombstones, live items become `Some(f(data))`.
    /// This avoids requiring `Default` on the output type.
    pub fn try_map_live_option<U, E>(
        self,
        mut f: impl FnMut(T) -> Result<U, E>,
    ) -> Result<Arena<I, Option<U>>, E> {
        let items = self
            .items
            .into_iter()
            .map(|item| {
                if item.deleted {
                    Ok(Item {
                        deleted: true,
                        data: None,
                    })
                } else {
                    Ok(Item {
                        deleted: false,
                        data: Some(f(item.data)?),
                    })
                }
            })
            .collect::<Result<Vec<_>, E>>()?;
        Ok(Arena::from_items(items))
    }

    /// Map live items with `f`, deleted items with `tombstone`.
    /// Returns a new arena preserving layout and indices.
    pub fn map_live<U>(
        self,
        mut f: impl FnMut(T) -> U,
        mut tombstone: impl FnMut(T) -> U,
    ) -> Arena<I, U> {
        let items = self
            .items
            .into_iter()
            .map(|item| Item {
                deleted: item.deleted,
                data: if item.deleted {
                    tombstone(item.data)
                } else {
                    f(item.data)
                },
            })
            .collect();
        Arena::from_items(items)
    }

    /// Map all items (live and deleted) infallibly.
    /// Returns a new arena preserving layout and indices.
    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> Arena<I, U> {
        let items = self
            .items
            .into_iter()
            .map(|item| Item {
                deleted: item.deleted,
                data: f(item.data),
            })
            .collect();
        Arena::from_items(items)
    }
}

/// `arena[id]` is [`get`](Arena::get) that panics where `get` returns `None`:
/// for a deleted tombstone and for an id this arena never allocated.
impl<T, I: Identifier> std::ops::Index<I> for Arena<I, T> {
    type Output = Item<T>;

    fn index(&self, index: I) -> &Self::Output {
        self.get(index)
            .unwrap_or_else(|| panic!("{index:?} is deleted or not in this arena"))
    }
}

/// Mutable counterpart of the [`Index`](std::ops::Index) impl: live items
/// only, panicking where [`get_mut`](Arena::get_mut) returns `None`.
impl<T, I: Identifier> std::ops::IndexMut<I> for Arena<I, T> {
    fn index_mut(&mut self, index: I) -> &mut Self::Output {
        self.get_mut(index)
            .unwrap_or_else(|| panic!("{index:?} is deleted or not in this arena"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A minimal identifier for testing.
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

    #[test]
    fn arena_alloc_and_get() {
        let mut arena: Arena<TestId, i32> = Arena::default();
        let id = arena.alloc(42);
        assert_eq!(**arena.get(id).unwrap(), 42);
        assert_eq!(arena.len(), 1);
    }

    #[test]
    fn arena_delete_tombstones_excluded_from_iter() {
        let mut arena: Arena<TestId, &str> = Arena::default();
        let a = arena.alloc("a");
        let _b = arena.alloc("b");
        let c = arena.alloc("c");

        assert!(arena.delete(a));
        // DESIGN NOTE: Arena::len() includes tombstones. A live_count() method would be useful.
        assert_eq!(arena.len(), 3);

        let live: Vec<&str> = arena.iter().map(|item| **item).collect();
        assert_eq!(live, vec!["b", "c"]);

        // get() skips deleted items too
        assert!(arena.get(a).is_none());
        assert!(arena.get(c).is_some());
    }

    #[test]
    fn arena_get_mut_skips_tombstones() {
        let mut arena: Arena<TestId, i32> = Arena::default();
        let a = arena.alloc(1);
        let b = arena.alloc(2);
        assert!(arena.delete(a));

        assert!(arena.get_mut(a).is_none());
        assert_eq!(**arena.get_mut(b).unwrap(), 2);
    }

    #[test]
    fn arena_delete_keeps_data_in_slot() {
        let mut arena: Arena<TestId, i32> = Arena::default();
        let id = arena.alloc(7);
        assert!(arena.delete(id));

        // The data stays in place until gc(); only the arena itself sees it.
        let slot = &arena.items[Id::from(id).raw()];
        assert!(slot.deleted());
        assert_eq!(**slot, 7);
    }

    #[test]
    fn arena_gc_drops_tombstones_and_remaps() {
        let mut arena: Arena<TestId, &str> = Arena::default();
        let a = arena.alloc("a");
        let b = arena.alloc("b");
        let c = arena.alloc("c");
        assert!(arena.delete(b));

        let map = arena.gc();
        assert_eq!(arena.len(), 2);
        assert_eq!(map.get(a), Some(TestId(Id::from_raw(0))));
        assert_eq!(map.get(b), None);
        let new_c = map.get(c).unwrap();
        assert_eq!(new_c, TestId(Id::from_raw(1)));
        assert_eq!(**arena.get(new_c).unwrap(), "c");
    }

    #[test]
    fn arena_delete_returns_false_for_already_deleted() {
        let mut arena: Arena<TestId, i32> = Arena::default();
        let id = arena.alloc(1);
        assert!(arena.delete(id));
        assert!(!arena.delete(id), "second delete should return false");
    }

    #[test]
    fn arena_alloc_with_id() {
        let mut arena: Arena<TestId, (TestId, String)> = Arena::default();
        let id = arena.alloc_with_id(|id| (id, "self-referential".to_string()));
        let item = arena.get(id).unwrap();
        assert_eq!(item.0, id);
        assert_eq!(item.1, "self-referential");
    }

    #[test]
    fn arena_is_empty() {
        let mut arena: Arena<TestId, i32> = Arena::default();
        assert!(arena.is_empty());
        let _ = arena.alloc(1);
        assert!(!arena.is_empty());
    }

    #[test]
    fn arena_next_id_increments() {
        let mut arena: Arena<TestId, i32> = Arena::default();
        let id0 = arena.next_id();
        let _ = arena.alloc(10);
        let id1 = arena.next_id();
        assert_ne!(id0, id1);
        assert_eq!(Id::from(id0).raw(), 0);
        assert_eq!(Id::from(id1).raw(), 1);
    }
}
