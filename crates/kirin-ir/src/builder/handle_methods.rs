//! The building methods of a [`Builder`] handle, each the method of the same
//! name on the [`BuilderStageInfo`] it borrows.

use super::block::BlockBuilder;
use super::cfg::CFGBuilder;
use super::digraph::DiGraphBuilder;
use super::error::{
    DuplicateSpecialization, SpecializeError, StagedFunctionError, UnknownSpecialization,
};
use super::handle::Builder;
use super::module::BuilderStageInfoModuleBuilder;
use super::results::BuilderStageInfoStatementResultBuilder;
use super::session::Savepoint;
use super::ssas::SSAMut;
use super::stage_fields::SymbolTableMut;
use super::staged::{
    BuilderStageInfoSpecializeBuilder, BuilderStageInfoSsaBuilder,
    BuilderStageInfoStagedFunctionBuilder, BuilderStageInfoStatementBuilder,
    BuilderStageInfoUntypedSsaBuilder, PlaceholderBuilder,
};
use super::ungraph::UnGraphBuilder;
use crate::node::function::CompileStage;
use crate::node::ssa::BuilderSSAInfo;
use crate::node::*;
use crate::{Dialect, GlobalSymbol, HasSignature, StagedNamePolicy};

impl<L: Dialect> Builder<'_, L> {
    /// See [`BuilderStageInfo::statement`](crate::BuilderStageInfo::statement).
    pub fn statement(&mut self) -> BuilderStageInfoStatementBuilder<'_, L> {
        self.inner.statement()
    }

    /// See [`BuilderStageInfo::ssa`](crate::BuilderStageInfo::ssa).
    pub fn ssa(&mut self) -> BuilderStageInfoSsaBuilder<'_, L> {
        self.inner.ssa()
    }

    /// See [`BuilderStageInfo::untyped_ssa`](crate::BuilderStageInfo::untyped_ssa).
    pub fn untyped_ssa(&mut self) -> BuilderStageInfoUntypedSsaBuilder<'_, L> {
        self.inner.untyped_ssa()
    }

    /// See [`BuilderStageInfo::statement_result`](crate::BuilderStageInfo::statement_result).
    pub fn statement_result(&mut self) -> BuilderStageInfoStatementResultBuilder<'_, L> {
        self.inner.statement_result()
    }

    /// See [`BuilderStageInfo::block_argument`](crate::BuilderStageInfo::block_argument).
    pub fn block_argument(&mut self) -> PlaceholderBuilder<'_, L> {
        self.inner.block_argument()
    }

    /// See [`BuilderStageInfo::graph_port`](crate::BuilderStageInfo::graph_port).
    pub fn graph_port(&mut self) -> PlaceholderBuilder<'_, L> {
        self.inner.graph_port()
    }

    /// See [`BuilderStageInfo::graph_capture`](crate::BuilderStageInfo::graph_capture).
    pub fn graph_capture(&mut self) -> PlaceholderBuilder<'_, L> {
        self.inner.graph_capture()
    }

    /// See [`BuilderStageInfo::block`](crate::BuilderStageInfo::block).
    pub fn block(&mut self) -> BlockBuilder<'_, L> {
        self.inner.block()
    }

    /// See [`BuilderStageInfo::cfg`](crate::BuilderStageInfo::cfg).
    pub fn cfg(&mut self) -> CFGBuilder<'_, L> {
        self.inner.cfg()
    }

    /// See [`BuilderStageInfo::digraph`](crate::BuilderStageInfo::digraph).
    pub fn digraph(&mut self) -> DiGraphBuilder<'_, L> {
        self.inner.digraph()
    }

    /// See [`BuilderStageInfo::ungraph`](crate::BuilderStageInfo::ungraph).
    pub fn ungraph(&mut self) -> UnGraphBuilder<'_, L> {
        self.inner.ungraph()
    }

    /// See [`BuilderStageInfo::staged_function`](crate::BuilderStageInfo::staged_function).
    pub fn staged_function(&mut self) -> BuilderStageInfoStagedFunctionBuilder<'_, L> {
        self.inner.staged_function()
    }

    /// See [`BuilderStageInfo::specialize`](crate::BuilderStageInfo::specialize).
    pub fn specialize(&mut self) -> BuilderStageInfoSpecializeBuilder<'_, L>
    where
        L: HasSignature<L>,
    {
        self.inner.specialize()
    }

    /// See [`BuilderStageInfo::redefine_specialization`](crate::BuilderStageInfo::redefine_specialization).
    pub fn redefine_specialization(
        &mut self,
        error: DuplicateSpecialization,
    ) -> Result<SpecializedFunction, SpecializeError>
    where
        L: HasSignature<L>,
    {
        self.inner.redefine_specialization(error)
    }

    /// See [`BuilderStageInfo::redefine_staged_function`](crate::BuilderStageInfo::redefine_staged_function).
    pub fn redefine_staged_function(&mut self, error: StagedFunctionError<L>) -> StagedFunction {
        self.inner.redefine_staged_function(error)
    }

    /// See [`BuilderStageInfo::invalidate_specialization`](crate::BuilderStageInfo::invalidate_specialization).
    pub fn invalidate_specialization(
        &mut self,
        specialization: SpecializedFunction,
    ) -> Result<(), UnknownSpecialization> {
        self.inner.invalidate_specialization(specialization)
    }

    /// See [`BuilderStageInfo::add_specialization_backedge`](crate::BuilderStageInfo::add_specialization_backedge).
    pub fn add_specialization_backedge(
        &mut self,
        callee: SpecializedFunction,
        caller: SpecializedFunction,
    ) -> Result<(), UnknownSpecialization> {
        self.inner.add_specialization_backedge(callee, caller)
    }

    /// See [`BuilderStageInfo::module`](crate::BuilderStageInfo::module).
    pub fn module(&mut self) -> BuilderStageInfoModuleBuilder<'_, L> {
        self.inner.module()
    }

    /// See [`BuilderStageInfo::add_module_member`](crate::BuilderStageInfo::add_module_member).
    pub fn add_module_member(&mut self, module: Module, member: Statement) {
        self.inner.add_module_member(module, member)
    }

    /// See [`BuilderStageInfo::try_add_module_member`](crate::BuilderStageInfo::try_add_module_member).
    pub fn try_add_module_member(
        &mut self,
        module: Module,
        member: Statement,
    ) -> Result<(), String> {
        self.inner.try_add_module_member(module, member)
    }

    /// See [`BuilderStageInfo::savepoint`](crate::BuilderStageInfo::savepoint).
    pub fn savepoint(&mut self) -> Savepoint {
        self.inner.savepoint()
    }

    /// See [`BuilderStageInfo::rollback_to`](crate::BuilderStageInfo::rollback_to).
    pub fn rollback_to(&mut self, savepoint: Savepoint) {
        self.inner.rollback_to(savepoint)
    }

    /// See [`BuilderStageInfo::release`](crate::BuilderStageInfo::release).
    pub fn release(&mut self, savepoint: Savepoint) {
        self.inner.release(savepoint)
    }

    /// See [`BuilderStageInfo::ssa_mut`](crate::BuilderStageInfo::ssa_mut).
    pub fn ssa_mut(&mut self, ssa: impl Into<SSAValue>) -> Option<SSAMut<'_, L>> {
        self.inner.ssa_mut(ssa)
    }

    /// See [`BuilderStageInfo::new_ssa_mut`](crate::BuilderStageInfo::new_ssa_mut).
    pub fn new_ssa_mut(&mut self, ssa: impl Into<SSAValue>) -> Option<&mut BuilderSSAInfo<L>> {
        self.inner.new_ssa_mut(ssa)
    }

    /// See [`BuilderStageInfo::set_name`](crate::BuilderStageInfo::set_name).
    pub fn set_name(&mut self, name: Option<GlobalSymbol>) {
        self.inner.set_name(name)
    }

    /// See [`BuilderStageInfo::set_stage_id`](crate::BuilderStageInfo::set_stage_id).
    pub fn set_stage_id(&mut self, id: Option<CompileStage>) {
        self.inner.set_stage_id(id)
    }

    /// See [`BuilderStageInfo::set_staged_name_policy`](crate::BuilderStageInfo::set_staged_name_policy).
    pub fn set_staged_name_policy(&mut self, policy: StagedNamePolicy) {
        self.inner.set_staged_name_policy(policy)
    }

    /// See [`BuilderStageInfo::symbol_table_mut`](crate::BuilderStageInfo::symbol_table_mut).
    pub fn symbol_table_mut(&mut self) -> SymbolTableMut<'_> {
        self.inner.symbol_table_mut()
    }

    /// See [`BuilderStageInfo::attach_statements_to_block`](crate::BuilderStageInfo::attach_statements_to_block).
    pub fn attach_statements_to_block(
        &mut self,
        block: Block,
        stmts: &[Statement],
        terminator: Option<Statement>,
    ) {
        self.inner
            .attach_statements_to_block(block, stmts, terminator)
    }

    /// See [`BuilderStageInfo::remap_block_identity`](crate::BuilderStageInfo::remap_block_identity).
    pub fn remap_block_identity(&mut self, stub: Block, real: Block) {
        self.inner.remap_block_identity(stub, real)
    }

    /// See [`BuilderStageInfo::attach_nodes_to_digraph`](crate::BuilderStageInfo::attach_nodes_to_digraph).
    pub fn attach_nodes_to_digraph(
        &mut self,
        dg: DiGraph,
        nodes: &[Statement],
        yields: &[SSAValue],
    ) {
        self.inner.attach_nodes_to_digraph(dg, nodes, yields)
    }

    /// See [`BuilderStageInfo::attach_nodes_to_ungraph`](crate::BuilderStageInfo::attach_nodes_to_ungraph).
    pub fn attach_nodes_to_ungraph(
        &mut self,
        ug: UnGraph,
        edge_stmts: &[Statement],
        node_stmts: &[Statement],
    ) {
        self.inner
            .attach_nodes_to_ungraph(ug, edge_stmts, node_stmts)
    }

    /// See [`BuilderStageInfo::link_statements`](crate::BuilderStageInfo::link_statements).
    pub fn link_statements(&mut self, ptrs: &[Statement]) -> LinkedList<Statement> {
        self.inner.link_statements(ptrs)
    }

    /// See [`BuilderStageInfo::link_blocks`](crate::BuilderStageInfo::link_blocks).
    pub fn link_blocks(&mut self, ptrs: &[Block]) -> LinkedList<Block> {
        self.inner.link_blocks(ptrs)
    }
}
