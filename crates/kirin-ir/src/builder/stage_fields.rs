//! The stage fields a builder may set directly.
//!
//! [`BuilderStageInfo`] dereferences to its [`StageArenas`](crate::StageArenas)
//! only immutably. A `&mut StageArenas` would let a session replace the arenas
//! or the symbol table wholesale (`mem::take`, `mem::swap`, assignment), and
//! with them the frames that undo the session, so a failed session could not
//! be rolled back. The builder exposes each mutation that is safe to undo
//! instead.

use std::ops::Deref;

use crate::node::function::CompileStage;
use crate::{BuilderStageInfo, Dialect, GlobalSymbol, InternTable, StagedNamePolicy, Symbol};

impl<L: Dialect> BuilderStageInfo<L> {
    /// Set the stage name for this context.
    pub fn set_name(&mut self, name: Option<GlobalSymbol>) {
        self.nodes.set_name(name);
    }

    /// Set the compile-stage ID for this context.
    pub fn set_stage_id(&mut self, id: Option<CompileStage>) {
        self.nodes.set_stage_id(id);
    }

    /// Set the policy controlling staged-function name/signature compatibility.
    pub fn set_staged_name_policy(&mut self, policy: StagedNamePolicy) {
        self.nodes.set_staged_name_policy(policy);
    }

    /// Intern symbols into the stage's symbol table. The table can be read
    /// and added to, but not replaced.
    pub fn symbol_table_mut(&mut self) -> SymbolTableMut<'_> {
        SymbolTableMut(&mut self.nodes.symbols)
    }
}

/// A builder's symbol table, which can only grow. Reads go through
/// [`Deref`] to the [`InternTable`].
#[derive(Debug)]
pub struct SymbolTableMut<'a>(&'a mut InternTable<String, Symbol>);

impl SymbolTableMut<'_> {
    /// Intern `item`, returning its existing symbol if it has one.
    pub fn intern(&mut self, item: String) -> Symbol {
        self.0.intern(item)
    }
}

impl Deref for SymbolTableMut<'_> {
    type Target = InternTable<String, Symbol>;

    fn deref(&self) -> &Self::Target {
        self.0
    }
}
