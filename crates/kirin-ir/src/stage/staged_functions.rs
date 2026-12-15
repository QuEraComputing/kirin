//! A stage's staged declarations together with their name index.
//!
//! The arena and the index live in one type so the index cannot drift: an
//! entry is inserted only through [`StagedFunctions::alloc`], a declaration's
//! `id` and `name` are never handed out mutably, and invalidation (the only
//! edit that changes a declaration's lookup visibility) goes through
//! [`StagedFunctions::invalidate`], which drops the entry from its bucket.
use std::ops::Deref;

use rustc_hash::FxHashMap;
use smallvec::SmallVec;

use crate::arena::Arena;
use crate::node::function::SpecializedFunctionInfo;
use crate::{Dialect, GlobalSymbol, SpecializedFunction, StagedFunction, StagedFunctionInfo};

type NameIndex = FxHashMap<GlobalSymbol, SmallVec<[StagedFunction; 1]>>;

/// Staged declarations plus an index of each name's live interfaces.
///
/// Reads go through `Deref` to the arena. There is no mutable access to a
/// whole declaration: specializations are edited through
/// [`specializations_mut`](Self::specializations_mut).
pub(crate) struct StagedFunctions<L: Dialect> {
    arena: Arena<StagedFunction, StagedFunctionInfo<L>>,
    /// Live (not invalidated) declarations per name, in declaration order.
    names: NameIndex,
}

impl<L: Dialect> StagedFunctions<L> {
    fn from_arena(arena: Arena<StagedFunction, StagedFunctionInfo<L>>) -> Self {
        let names = Self::index(&arena);
        Self { arena, names }
    }

    fn index(arena: &Arena<StagedFunction, StagedFunctionInfo<L>>) -> NameIndex {
        let mut names = NameIndex::default();
        for info in arena.iter().filter(|info| !info.invalidated) {
            if let Some(name) = info.name {
                names.entry(name).or_default().push(info.id);
            }
        }
        names
    }

    /// The arena of all declarations, invalidated ones included.
    pub(crate) fn arena(&self) -> &Arena<StagedFunction, StagedFunctionInfo<L>> {
        &self.arena
    }

    /// Add a declaration; `info.id` must be [`next_id`](Arena::next_id).
    pub(crate) fn alloc(&mut self, info: StagedFunctionInfo<L>) -> StagedFunction {
        debug_assert_eq!(info.id, self.arena.next_id());
        if let (Some(name), false) = (info.name, info.invalidated) {
            self.names.entry(name).or_default().push(info.id);
        }
        self.arena.alloc(info)
    }

    /// The live declarations named `name`, in declaration order.
    pub(crate) fn named(&self, name: GlobalSymbol) -> &[StagedFunction] {
        let live = self.names.get(&name).map_or(&[][..], |ids| ids.as_slice());
        debug_assert!(live.iter().all(|id| !self.arena[*id].invalidated));
        live
    }

    /// Invalidate a declaration and its specializations. Invalidation is
    /// one-way, so the declaration leaves its name bucket for good.
    pub(crate) fn invalidate(&mut self, id: StagedFunction) {
        let info = &mut self.arena[id];
        info.invalidate();
        if let Some(name) = info.name
            && let Some(ids) = self.names.get_mut(&name)
        {
            ids.retain(|live| *live != id);
            if ids.is_empty() {
                self.names.remove(&name);
            }
        }
    }

    /// The specializations of a declaration, for adding or invalidating one.
    pub(crate) fn specializations_mut(
        &mut self,
        id: StagedFunction,
    ) -> Option<&mut Vec<SpecializedFunctionInfo>> {
        self.arena.get_mut(id).map(|info| &mut info.specializations)
    }

    pub(crate) fn specialization_mut(
        &mut self,
        id: SpecializedFunction,
    ) -> Option<&mut SpecializedFunctionInfo> {
        let (staged_function, index) = id.id();
        self.specializations_mut(staged_function)?.get_mut(index)
    }

    pub(crate) fn reserve(&mut self, additional: usize) {
        self.arena.items.reserve(additional);
        self.names.reserve(additional);
    }
}

impl<L: Dialect> Deref for StagedFunctions<L> {
    type Target = Arena<StagedFunction, StagedFunctionInfo<L>>;

    fn deref(&self) -> &Self::Target {
        &self.arena
    }
}

impl<L: Dialect> Default for StagedFunctions<L> {
    fn default() -> Self {
        Self::from_arena(Arena::default())
    }
}

impl<L: Dialect> Clone for StagedFunctions<L>
where
    StagedFunctionInfo<L>: Clone,
{
    fn clone(&self) -> Self {
        Self {
            arena: self.arena.clone(),
            names: self.names.clone(),
        }
    }
}

/// The index is derived state: debug output shows only the declarations.
impl<L: Dialect> std::fmt::Debug for StagedFunctions<L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.arena.fmt(f)
    }
}

/// Serialized as the bare arena; the index is rebuilt on deserialization.
#[cfg(feature = "serde")]
impl<L: Dialect> serde::Serialize for StagedFunctions<L>
where
    StagedFunctionInfo<L>: serde::Serialize,
{
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.arena.serialize(serializer)
    }
}

#[cfg(feature = "serde")]
impl<'de, L: Dialect> serde::Deserialize<'de> for StagedFunctions<L>
where
    StagedFunctionInfo<L>: serde::Deserialize<'de>,
{
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Arena::deserialize(deserializer).map(Self::from_arena)
    }
}

#[cfg(test)]
mod tests {
    use super::StagedFunctions;
    use crate::testing::dialect::{TestType, new_stage};
    use crate::{GlobalSymbol, Signature};

    #[test]
    fn index_matches_a_rebuild_and_drops_redefined_interfaces() {
        let mut stage = new_stage();
        let sig = || {
            Signature::new()
                .takes([TestType::Any])
                .returns(TestType::Any)
        };
        for key in 0..8 {
            stage
                .staged_function()
                .name(GlobalSymbol::from(key))
                .signature(sig())
                .new()
                .unwrap();
        }
        let mut live = None;
        for _ in 0..64 {
            let error = stage
                .staged_function()
                .name(GlobalSymbol::from(3))
                .signature(sig())
                .new()
                .unwrap_err();
            live = Some(stage.redefine_staged_function(error));
        }
        let functions = &stage.nodes.staged_functions;
        assert_eq!(functions.named(GlobalSymbol::from(3)), [live.unwrap()]);
        assert_eq!(functions.names, StagedFunctions::index(functions.arena()));
        assert_eq!(functions.names.len(), 8);
    }
}
