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
#[derive(Clone, Debug, Default)]
pub(crate) struct Modules {
    arena: Arena<Module, ModuleInfo>,
    by_name: FxHashMap<Symbol, Module>,
    /// Named members, keyed by their module and declared name.
    symbols: FxHashMap<(Module, Symbol), Statement>,
}

impl Modules {
    pub(crate) fn member_by_symbol(&self, module: Module, name: Symbol) -> Option<Statement> {
        self.symbols.get(&(module, name)).copied()
    }

    pub(crate) fn insert_symbol(
        &mut self,
        module: Module,
        name: Symbol,
        member: Statement,
    ) -> Result<(), String> {
        if self.arena.get(module).is_none() {
            return Err(format!("unknown module {module:?}"));
        }
        match self.symbols.entry((module, name)) {
            std::collections::hash_map::Entry::Occupied(_) => {
                Err(format!("duplicate module symbol {name:?} in {module:?}"))
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(member);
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
