use rustc_hash::FxHashMap;

use crate::arena::{Arena, GetInfo, Id, Item};
use crate::{Dialect, Symbol, identifier};

use super::block::StatementIter;
use super::linked_list::LinkedList;
use super::stmt::Statement;

identifier! {
    /// A unique identifier for a module: a non-callable container of
    /// top-level statements within one stage.
    struct Module
}

/// The arena record for a [`Module`].
///
/// A module owns an ordered list of member statements, such as function
/// definitions. Each member has the module as its `parent` and is chained to
/// its neighbours through `prev`/`next`, the same way a block chains its
/// non-terminator statements. A module is not a statement and is never
/// executed; specialization records keep pointing at the member statements.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ModuleInfo {
    pub(crate) id: Module,
    /// A stage-local name, unique among the stage's modules.
    pub(crate) name: Option<Symbol>,
    pub(crate) members: LinkedList<Statement>,
}

impl ModuleInfo {
    pub fn id(&self) -> Module {
        self.id
    }

    pub fn name(&self) -> Option<Symbol> {
        self.name
    }

    /// Summary of the member chain: first member, last member, and count.
    pub fn members(&self) -> &LinkedList<Statement> {
        &self.members
    }
}

/// A stage's modules, indexed by name, with an index of their named members.
///
/// [`alloc`](Self::alloc) is the only way to add a module, and it keeps
/// `by_name` in step with the arena, so a name lookup or duplicate check is
/// O(1). Nothing changes a module's `name` after allocation.
/// [`insert_symbol`](Self::insert_symbol) is the only writer of `symbols`.
///
/// Only the arena is serialized. Deserializing `Modules` rebuilds `by_name`;
/// `symbols` is rebuilt by [`StageInfo`](crate::StageInfo) deserialization,
/// which has the member statements and their names.
#[derive(Debug, Default)]
pub(crate) struct Modules {
    arena: Arena<Module, ModuleInfo>,
    by_name: FxHashMap<Symbol, Module>,
    /// Named members, keyed by their module and declared name.
    symbols: FxHashMap<(Module, Symbol), Statement>,
    /// The `symbols` keys inserted while a builder-session frame is open,
    /// so rolling a frame back can remove them.
    inserted: Vec<(Module, Symbol)>,
    /// The length of `inserted` when each open frame began, innermost last.
    frames: Vec<usize>,
}

/// A copy of the index as it is now, without its open frames.
impl Clone for Modules {
    fn clone(&self) -> Self {
        Self {
            arena: self.arena.clone(),
            by_name: self.by_name.clone(),
            symbols: self.symbols.clone(),
            inserted: Vec::new(),
            frames: Vec::new(),
        }
    }
}

impl Modules {
    pub(crate) fn member_by_symbol(&self, module: Module, name: Symbol) -> Option<Statement> {
        self.symbols.get(&(module, name)).copied()
    }

    /// Index a member, or return `Err(name)` if the module already has a
    /// member with that name. The caller ensures `module` is live.
    pub(crate) fn insert_symbol(
        &mut self,
        module: Module,
        name: Symbol,
        member: Statement,
    ) -> Result<(), Symbol> {
        match self.symbols.entry((module, name)) {
            std::collections::hash_map::Entry::Occupied(_) => Err(name),
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(member);
                if !self.frames.is_empty() {
                    self.inserted.push((module, name));
                }
                Ok(())
            }
        }
    }

    pub(crate) fn arena(&self) -> &Arena<Module, ModuleInfo> {
        &self.arena
    }

    pub(crate) fn members_mut(&mut self, module: Module) -> Option<&mut LinkedList<Statement>> {
        Some(&mut self.arena.get_mut(module)?.members)
    }

    pub(crate) fn by_name(&self, name: Symbol) -> Option<Module> {
        self.by_name.get(&name).copied()
    }

    /// Open a builder-session frame.
    pub(crate) fn begin_frame(&mut self) {
        self.arena.begin_frame();
        self.frames.push(self.inserted.len());
    }

    /// Close the innermost frame, undoing what was done since it began: the
    /// modules allocated and the members named since are forgotten, and a
    /// changed module is restored. Costs what the frame did.
    pub(crate) fn rollback_frame(&mut self) {
        let Some(mark) = self.frames.pop() else {
            return;
        };
        let base = self.arena.frame_base().unwrap_or(self.arena.len());
        for item in &self.arena.items[base..] {
            if let Some(name) = item.name
                && self.by_name.get(&name) == Some(&item.id)
            {
                self.by_name.remove(&name);
            }
        }
        self.arena.rollback_frame();
        for key in self.inserted.drain(mark..) {
            self.symbols.remove(&key);
        }
    }

    /// Close the innermost frame, keeping what was done since it began.
    pub(crate) fn commit_frame(&mut self) {
        self.arena.commit_frame();
        if self.frames.pop().is_some() && self.frames.is_empty() {
            self.inserted.clear();
        }
    }

    /// Allocate an empty module, or return `Err(name)` if the stage already
    /// has a module with that name.
    pub(crate) fn alloc(&mut self, name: Option<Symbol>) -> Result<Module, Symbol> {
        if let Some(name) = name
            && self.by_name.contains_key(&name)
        {
            return Err(name);
        }
        let id = self.arena.alloc_with_id(|id| ModuleInfo {
            id,
            name,
            members: LinkedList::new(),
        });
        if let Some(name) = name {
            self.by_name.insert(name, id);
        }
        Ok(id)
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for Modules {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(&self.arena, serializer)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Modules {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let arena = <Arena<Module, ModuleInfo> as serde::Deserialize>::deserialize(deserializer)?;
        let mut by_name = FxHashMap::default();
        for info in arena.iter() {
            if let Some(name) = info.name
                && by_name.insert(name, info.id).is_some()
            {
                return Err(serde::de::Error::custom("duplicate module name"));
            }
        }
        Ok(Self {
            arena,
            by_name,
            // Filled by `StageInfo` deserialization, which has the members.
            symbols: FxHashMap::default(),
            inserted: Vec::new(),
            frames: Vec::new(),
        })
    }
}

impl<L: Dialect> GetInfo<L> for Module {
    type Info = Item<ModuleInfo>;

    fn get_info<'a>(&self, stage: &'a crate::StageInfo<L>) -> Option<&'a Self::Info> {
        stage.modules.arena().get(*self)
    }
}

impl Module {
    /// The module's member statements, in order.
    pub fn members<'a, L: Dialect>(&self, stage: &'a crate::StageInfo<L>) -> StatementIter<'a, L> {
        StatementIter::over(self.expect_info(stage).members, stage)
    }
}
