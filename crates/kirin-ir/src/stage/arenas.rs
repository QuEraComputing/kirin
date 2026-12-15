use crate::arena::Arena;
use crate::node::cfg::CFGInfo;
use crate::node::digraph::{DiGraph, DiGraphInfo};
use crate::node::function::CompileStage;
use crate::node::module::{Module, ModuleInfo, Modules};
use crate::node::ungraph::{UnGraph, UnGraphInfo};
use crate::{Dialect, InternTable, node::*};
use rustc_hash::FxHashMap;
use smallvec::SmallVec;

/// Shared arena storage for all IR nodes except SSA values.
///
/// Both [`StageInfo`](crate::StageInfo) and [`BuilderStageInfo`](crate::BuilderStageInfo)
/// contain an `Arenas<L>`. The only difference between the two stage-info
/// types is the SSA arena (`SSAInfo` vs `BuilderSSAInfo`); everything else
/// lives here.
///
/// Accessor methods defined on `Arenas` are available on both stage-info
/// types via `Deref`/`DerefMut`.
///
/// Re-exported at the crate root as [`StageArenas`](crate::StageArenas).
#[derive(Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(bound(
        serialize = "L: serde::Serialize, L::Type: serde::Serialize",
        deserialize = "L: serde::Deserialize<'de>, L::Type: serde::Deserialize<'de>"
    ))
)]
pub struct Arenas<L: Dialect> {
    pub(crate) name: Option<GlobalSymbol>,
    pub(crate) stage_id: Option<CompileStage>,
    pub(crate) staged_functions: Arena<StagedFunction, StagedFunctionInfo<L>>,
    // A name may have several interfaces. Rebuild lazily after deserialization
    // or unrestricted mutation. Invalidation is checked on the live arena.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub(crate) staged_names: Option<FxHashMap<GlobalSymbol, SmallVec<[StagedFunction; 1]>>>,
    pub(crate) staged_name_policy: StagedNamePolicy,
    pub(crate) cfgs: Arena<CFG, CFGInfo<L>>,
    pub(crate) blocks: Arena<Block, BlockInfo<L>>,
    pub(crate) statements: Arena<Statement, StatementInfo<L>>,
    pub(crate) digraphs: Arena<DiGraph, DiGraphInfo<L>>,
    pub(crate) ungraphs: Arena<UnGraph, UnGraphInfo<L>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub(crate) modules: Modules,
    pub(crate) symbols: InternTable<String, Symbol>,
}

impl<L> Default for Arenas<L>
where
    L: Dialect,
{
    fn default() -> Self {
        Self {
            name: None,
            stage_id: None,
            staged_functions: Arena::default(),
            staged_names: None,
            staged_name_policy: StagedNamePolicy::default(),
            cfgs: Arena::default(),
            blocks: Arena::default(),
            statements: Arena::default(),
            digraphs: Arena::default(),
            ungraphs: Arena::default(),
            modules: Modules::default(),
            symbols: InternTable::default(),
        }
    }
}

impl<L> Clone for Arenas<L>
where
    L: Dialect,
    StatementInfo<L>: Clone,
{
    fn clone(&self) -> Self {
        Self {
            name: self.name,
            stage_id: self.stage_id,
            staged_functions: self.staged_functions.clone(),
            staged_names: None,
            staged_name_policy: self.staged_name_policy,
            cfgs: self.cfgs.clone(),
            blocks: self.blocks.clone(),
            statements: self.statements.clone(),
            digraphs: self.digraphs.clone(),
            ungraphs: self.ungraphs.clone(),
            modules: self.modules.clone(),
            symbols: self.symbols.clone(),
        }
    }
}

impl<L: Dialect> Arenas<L> {
    pub(crate) fn register_staged(&mut self, info: StagedFunctionInfo<L>) {
        if let (Some(name), Some(names)) = (info.name, &mut self.staged_names) {
            names.entry(name).or_default().push(info.id);
        }
        let _ = self.staged_functions.alloc(info);
    }

    pub(crate) fn named_interfaces(&mut self, name: GlobalSymbol) -> Vec<StagedFunction> {
        if self.staged_functions.is_empty() {
            return Vec::new();
        }
        let names = self.staged_names.get_or_insert_with(|| {
            let mut names = FxHashMap::<_, SmallVec<[_; 1]>>::default();
            for item in self.staged_functions.iter() {
                if let Some(name) = item.name {
                    names.entry(name).or_default().push(item.id);
                }
            }
            names
        });
        names
            .get(&name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|id| {
                self.staged_functions
                    .get(*id)
                    .is_some_and(|f| !f.invalidated)
            })
            .collect()
    }

    /// Get the optional stage name for this context.
    pub fn name(&self) -> Option<GlobalSymbol> {
        self.name
    }

    /// Set the stage name for this context.
    pub fn set_name(&mut self, name: Option<GlobalSymbol>) {
        self.name = name;
    }

    /// Get the compile-stage ID assigned by the program, if any.
    pub fn stage_id(&self) -> Option<CompileStage> {
        self.stage_id
    }

    /// Set the compile-stage ID for this context.
    pub fn set_stage_id(&mut self, id: Option<CompileStage>) {
        self.stage_id = id;
    }

    /// Get a reference to the statements arena.
    pub fn statement_arena(&self) -> &Arena<Statement, StatementInfo<L>> {
        &self.statements
    }

    /// Get a mutable reference to the statements arena.
    pub(crate) fn statement_arena_mut(&mut self) -> &mut Arena<Statement, StatementInfo<L>> {
        &mut self.statements
    }

    /// Get a reference to the symbols intern table.
    pub fn symbol_table(&self) -> &InternTable<String, Symbol> {
        &self.symbols
    }

    /// Get a mutable reference to the symbols intern table.
    pub fn symbol_table_mut(&mut self) -> &mut InternTable<String, Symbol> {
        &mut self.symbols
    }

    /// Get a reference to the staged functions arena.
    pub fn staged_function_arena(&self) -> &Arena<StagedFunction, StagedFunctionInfo<L>> {
        &self.staged_functions
    }

    /// Get the policy controlling staged-function name/signature compatibility.
    pub fn staged_name_policy(&self) -> StagedNamePolicy {
        self.staged_name_policy
    }

    /// Set the policy controlling staged-function name/signature compatibility.
    pub fn set_staged_name_policy(&mut self, policy: StagedNamePolicy) {
        self.staged_name_policy = policy;
    }

    /// Get a reference to the cfgs arena.
    pub fn cfg_arena(&self) -> &Arena<CFG, CFGInfo<L>> {
        &self.cfgs
    }

    /// Get a reference to the blocks arena.
    pub fn block_arena(&self) -> &Arena<Block, BlockInfo<L>> {
        &self.blocks
    }

    /// Get a reference to the directed graph arena.
    pub fn digraph_arena(&self) -> &Arena<DiGraph, DiGraphInfo<L>> {
        &self.digraphs
    }

    /// Get a reference to the modules arena.
    pub fn module_arena(&self) -> &Arena<Module, ModuleInfo> {
        self.modules.arena()
    }

    /// The stage's module named `name`, if any.
    pub fn module_by_name(&self, name: Symbol) -> Option<Module> {
        self.modules.by_name(name)
    }

    /// Get a reference to the undirected graph arena.
    pub fn ungraph_arena(&self) -> &Arena<UnGraph, UnGraphInfo<L>> {
        &self.ungraphs
    }
}
