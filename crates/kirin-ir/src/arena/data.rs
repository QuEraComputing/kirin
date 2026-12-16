use super::id::{Id, Identifier};
use super::item::Item;

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(bound(
        serialize = "T: serde::Serialize",
        deserialize = "T: serde::Deserialize<'de>"
    ))
)]
pub struct Arena<I: Identifier, T> {
    pub(crate) items: Vec<Item<T>>,
    marker: std::marker::PhantomData<I>,
}

impl<I: Identifier, T> Default for Arena<I, T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            marker: std::marker::PhantomData,
        }
    }
}

impl<I: Identifier, T> Arena<I, T> {
    /// The slot that the next allocation would use.
    ///
    /// # Panics
    /// Panics if the index exceeds `u32::MAX`. Deleted slots still count.
    pub fn next_id(&self) -> I {
        I::from(Id::new(self.items.len()))
    }

    /// The slot that the next allocation would use, or `None` once the arena
    /// holds [`Id::MAX_SLOTS`] slots. Deleted slots still count.
    pub fn try_next_id(&self) -> Option<I> {
        Id::try_new(self.items.len()).map(I::from)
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
    ///
    /// # Panics
    /// Panics before insertion if [`Self::next_id`] exceeds the slot limit.
    #[must_use]
    pub fn alloc(&mut self, item: T) -> I {
        let id = self.next_id();
        self.items.push(Item::new(item));
        id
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

    /// Construct an item with its identifier and insert it.
    ///
    /// # Panics
    /// Panics before calling `f` if [`Self::next_id`] exceeds the slot limit.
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
        self.items
            .get_mut(id.into().into().raw())
            .filter(|arena_item| !arena_item.deleted)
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
        self.items
            .iter()
            .enumerate()
            .filter(|(_, arena_item)| !arena_item.deleted)
            .map(|(raw, arena_item)| (I::from(Id::from_allocated(raw)), arena_item))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Item<T>> {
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
        Ok(Arena {
            items,
            marker: std::marker::PhantomData,
        })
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
        Ok(Arena {
            items,
            marker: std::marker::PhantomData,
        })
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
        Arena {
            items,
            marker: std::marker::PhantomData,
        }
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
        Arena {
            items,
            marker: std::marker::PhantomData,
        }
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
        assert_eq!(map.get(a), Some(TestId(Id::new(0))));
        assert_eq!(map.get(b), None);
        let new_c = map.get(c).unwrap();
        assert_eq!(new_c, TestId(Id::new(1)));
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
