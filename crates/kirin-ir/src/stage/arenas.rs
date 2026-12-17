use super::staged_functions::StagedFunctions;
use crate::arena::Arena;
use crate::node::cfg::CFGInfo;
use crate::node::digraph::{DiGraph, DiGraphInfo};
use crate::node::function::CompileStage;
use crate::node::module::{Module, ModuleInfo, Modules};
use crate::node::ungraph::{UnGraph, UnGraphInfo};
use crate::{Dialect, InternTable, node::*};

/// Shared arena storage for all IR nodes except SSA values.
///
/// Both [`StageInfo`](crate::StageInfo) and [`BuilderStageInfo`](crate::BuilderStageInfo)
/// contain an `Arenas<L>`. The only difference between the two stage-info
/// types is the SSA arena (`SSAInfo` vs `BuilderSSAInfo`); everything else
/// lives here.
///
/// Accessor methods defined on `Arenas` are available on both stage-info
/// types via `Deref`. Only `StageInfo` dereferences to it mutably: a builder
/// session's undo frames live inside the arenas, so `BuilderStageInfo` offers
/// its own setters and an append-only
/// [`symbol_table_mut`](crate::BuilderStageInfo::symbol_table_mut) instead.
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
    pub(crate) staged_functions: StagedFunctions<L>,
    pub(crate) staged_name_policy: StagedNamePolicy,
    pub(crate) cfgs: Arena<CFG, CFGInfo<L>>,
    pub(crate) blocks: Arena<Block, BlockInfo<L>>,
    pub(crate) statements: Arena<Statement, StatementInfo<L>>,
    pub(crate) digraphs: Arena<DiGraph, DiGraphInfo<L>>,
    pub(crate) ungraphs: Arena<UnGraph, UnGraphInfo<L>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub(crate) modules: Modules,
    pub(crate) symbols: InternTable<String, Symbol>,
    /// Each open builder-session frame, innermost last: its serial and the
    /// name, stage id and name policy when it began. A clone carries none:
    /// it is a copy of the current state, so a failed session on it cannot
    /// undo what was done before the copy, a savepoint taken before the copy
    /// is not open on it, and a copy put in place of a lent builder fails
    /// that builder's check.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub(crate) frames: Vec<(u64, StageScalars)>,
}

/// The fields of [`Arenas`] that are not arenas, as a frame saves them.
pub(crate) type StageScalars = (Option<GlobalSymbol>, Option<CompileStage>, StagedNamePolicy);

impl<L> Default for Arenas<L>
where
    L: Dialect,
{
    fn default() -> Self {
        Self {
            name: None,
            stage_id: None,
            staged_functions: StagedFunctions::default(),
            staged_name_policy: StagedNamePolicy::default(),
            cfgs: Arena::default(),
            blocks: Arena::default(),
            statements: Arena::default(),
            digraphs: Arena::default(),
            ungraphs: Arena::default(),
            modules: Modules::default(),
            symbols: InternTable::default(),
            frames: Vec::new(),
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
            staged_name_policy: self.staged_name_policy,
            cfgs: self.cfgs.clone(),
            blocks: self.blocks.clone(),
            statements: self.statements.clone(),
            digraphs: self.digraphs.clone(),
            ungraphs: self.ungraphs.clone(),
            modules: self.modules.clone(),
            symbols: self.symbols.clone(),
            frames: Vec::new(),
        }
    }
}

impl<L: Dialect> Arenas<L> {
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
        self.staged_functions.arena()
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
