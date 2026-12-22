use std::collections::HashSet;

use smallvec::SmallVec;

use crate::arena::{GetInfo, GetInfoMut};
use crate::node::linked_list::{LinkedList, LinkedListNode};
use crate::{
    Block, BlockArgument, BlockInfo, BlockParent, CFG, Dialect, SSAInfo, SSAKind, Statement,
    StatementParent,
};

use crate::rewrite::rewriter::{
    MutationEvent, RewriteError, Rewriter, add_predecessor, remove_predecessor,
};

/// Shared lookups and block-list plumbing for the CFG surgery methods.
impl<'a, L: Dialect, S: crate::MutationSink> Rewriter<'a, L, S> {
    /// The CFG whose block list holds the live block `block`, or
    /// [`RewriteError::UnknownBlock`] / [`RewriteError::BlockNotInCfg`].
    pub(super) fn owning_cfg(&self, block: Block) -> Result<CFG, RewriteError> {
        match self.live_block(block)?.parent {
            Some(BlockParent::CFG(cfg)) => Ok(cfg),
            _ => Err(RewriteError::BlockNotInCfg(block)),
        }
    }

    /// Make `terminator` the terminator of `block`, with `block` as its
    /// parent, or leave `block` with none.
    pub(super) fn set_terminator(&mut self, block: Block, terminator: Option<Statement>) {
        if let Some(terminator) = terminator
            && let Some(info) = terminator.get_info_mut(self.stage)
        {
            info.parent = Some(StatementParent::Block(block));
        }
        if let Some(info) = block.get_info_mut(self.stage) {
            info.terminator = terminator;
        }
    }

    /// The statement chain starting at `head`, following `next` links.
    pub(in crate::rewrite) fn chain_from(&self, head: Option<Statement>) -> Vec<Statement> {
        let mut out = Vec::new();
        let mut current = head;
        while let Some(stmt) = current {
            out.push(stmt);
            current = stmt.get_info(self.stage).and_then(|item| item.node.next);
        }
        out
    }

    /// Every statement of `block`: the non-terminator chain, then the terminator.
    pub(in crate::rewrite) fn block_statements(&self, block: Block) -> Vec<Statement> {
        let Some(info) = block.get_info(self.stage) else {
            return Vec::new();
        };
        let mut out = self.chain_from(info.statements.head);
        out.extend(info.terminator);
        out
    }

    /// The set of blocks `block` may transfer control to: its terminator's
    /// successors, or none if it has no terminator.
    ///
    /// Only a terminator has successors (`verify_derived` reports any other
    /// statement that does), so the rest of the block is not read: this costs
    /// the terminator's successors, not the block's size.
    pub(super) fn block_successors(&self, block: Block) -> HashSet<Block> {
        let Some(terminator) = block.get_info(self.stage).and_then(|info| info.terminator) else {
            return HashSet::new();
        };
        terminator
            .expect_info(self.stage)
            .definition
            .successors()
            .map(|successor| successor.target())
            .collect()
    }

    /// Bring the predecessor mirror in line after `source`'s successor set
    /// changed from `before` to `after`.
    pub(super) fn update_predecessors(
        &mut self,
        source: Block,
        before: &HashSet<Block>,
        after: &HashSet<Block>,
    ) {
        for &target in before.difference(after) {
            remove_predecessor(self.stage, target, source);
        }
        for &target in after.difference(before) {
            add_predecessor(self.stage, target, source);
        }
    }

    /// Reject removing `block` if a predecessor outside `allowed` still
    /// branches to it, so a rejected removal leaves the stage untouched and an
    /// accepted one leaves no edge naming a tombstoned block.
    pub(super) fn check_no_outside_predecessors(
        &self,
        block: Block,
        allowed: &[Block],
    ) -> Result<(), RewriteError> {
        match self
            .live_block(block)?
            .predecessors
            .iter()
            .find(|pred| !allowed.contains(pred))
        {
            Some(&pred) => Err(RewriteError::BlockHasPredecessors { block, pred }),
            None => Ok(()),
        }
    }

    /// Allocate block argument `index` of `block`.
    pub(super) fn alloc_block_argument(
        &mut self,
        block: Block,
        index: usize,
        ty: L::Type,
    ) -> BlockArgument {
        self.stage
            .ssas
            .alloc_with_id(|id| {
                Some(SSAInfo::new(
                    id,
                    None,
                    ty,
                    SSAKind::BlockArgument(block, index),
                ))
            })
            .into()
    }

    /// Allocate an empty block under `parent` with arguments of `arg_types`.
    /// Linking it into a list is left to the caller.
    pub(in crate::rewrite) fn alloc_block(
        &mut self,
        parent: Option<BlockParent>,
        arg_types: impl IntoIterator<Item = L::Type>,
    ) -> Block {
        let block = self.stage.nodes.blocks.alloc_with_id(|id| {
            BlockInfo::builder()
                .maybe_parent(parent)
                .node(LinkedListNode::new(id))
                .arguments(Vec::new())
                .predecessors(SmallVec::new())
                .new()
        });
        let args: Vec<BlockArgument> = arg_types
            .into_iter()
            .enumerate()
            .map(|(index, ty)| self.alloc_block_argument(block, index, ty))
            .collect();
        if let Some(info) = block.get_info_mut(self.stage) {
            info.arguments = args;
        }
        block
    }

    /// Allocate an empty block in `cfg` and link it between `prev` and `next`.
    ///
    /// Records [`MutationEvent::ChangedBlockList`].
    pub(super) fn create_block(
        &mut self,
        cfg: CFG,
        prev: Option<Block>,
        next: Option<Block>,
        arg_types: impl IntoIterator<Item = L::Type>,
    ) -> Block {
        let block = self.alloc_block(Some(BlockParent::CFG(cfg)), arg_types);

        self.link(LinkedList::single(block), cfg, prev, next);

        self.record(MutationEvent::ChangedBlockList { cfg });
        block
    }
}
