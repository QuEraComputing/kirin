//! Erasing and tombstoning bodies.

use rustc_hash::FxHashSet;
use smallvec::SmallVec;

use super::bodies_of;
use crate::arena::GetInfo;
use crate::{
    Block, BlockParent, Body, CFG, Dialect, MutationEvent, RewriteError, Rewriter, SSAValue,
    Statement, StatementParent, Use,
};

impl<L: Dialect> Rewriter<'_, L> {
    /// Erase `body`: tombstone it together with everything it holds
    /// (arguments, ports, statements, results, nested bodies). The uses those
    /// statements made are dropped and their outgoing edges are removed from
    /// the predecessor mirror.
    ///
    /// `body` must be one of:
    /// - a block in a CFG, which is unlinked from the CFG's block list;
    /// - a body this `Rewriter` created that no statement owns yet, such as a
    ///   [`Rewriter::new_block`] block a pattern gives up on.
    ///
    /// A body owned by a statement is erased with that statement
    /// ([`Rewriter::erase_statement`]) or dropped from it by
    /// [`Rewriter::replace_statement`].
    ///
    /// Rejects, leaving the stage untouched, if:
    /// - `body` is unknown ([`RewriteError::UnknownBody`]);
    /// - a statement owns it ([`RewriteError::BodyOwnedElsewhere`]);
    /// - nothing owns it but this `Rewriter` did not create it
    ///   ([`RewriteError::BodyNotDetached`]);
    /// - a block outside it branches to a block it deletes: one of its own
    ///   blocks or a block nested at any depth in its statements' bodies
    ///   ([`RewriteError::BlockHasPredecessors`]); retarget those edges first.
    ///   Branches between blocks it deletes, such as a self-loop, are fine;
    /// - a value it defines at top level is used outside it (values in nested
    ///   bodies are not checked; `verify_derived` catches those)
    ///   ([`RewriteError::BlockArgumentInUse`] /
    ///   [`RewriteError::StatementResultsInUse`] /
    ///   [`RewriteError::PortInUse`]); replace those uses first.
    ///
    /// For a block in a CFG, records [`MutationEvent::ChangedBlockList`] then
    /// [`MutationEvent::ChangedCfg`]. A body no statement owns is not part of
    /// the IR, so erasing it records no event.
    pub fn erase_body(&mut self, body: impl Into<Body>) -> Result<(), RewriteError> {
        let body = body.into();
        let cfg = self.erasable_from(body)?;
        self.check_no_outside_references(body)?;

        match (body, cfg) {
            (Body::Block(block), Some(cfg)) => {
                self.unlink(block, cfg);
                self.tombstone_block(block);
                self.events.push(MutationEvent::ChangedBlockList { cfg });
                self.events.push(MutationEvent::ChangedCfg { cfg });
            }
            _ => {
                self.unowned_bodies.remove(&body);
                self.tombstone_body(body);
            }
        }
        Ok(())
    }

    /// Check that `body` can be erased on its own, returning the CFG to unlink
    /// it from if it is a block in one, or `None` if it is a body this
    /// `Rewriter` created that nothing owns.
    fn erasable_from(&self, body: Body) -> Result<Option<CFG>, RewriteError> {
        if let Body::Block(block) = body {
            let info = block
                .get_info(self.stage)
                .ok_or(RewriteError::UnknownBody(body))?;
            if let Some(BlockParent::CFG(cfg)) = info.parent {
                return Ok(Some(cfg));
            }
        }
        if self.body_owner(body)?.is_some() {
            return Err(RewriteError::BodyOwnedElsewhere(body));
        }
        if !self.unowned_bodies.contains(&body) {
            return Err(RewriteError::BodyNotDetached(body));
        }
        Ok(None)
    }

    /// Reject erasing `body` if a block outside it branches to a block it
    /// deletes, at any depth, or a value it defines is used outside it.
    ///
    /// The values checked are those `body` defines at its top level: block
    /// arguments, graph ports, and results of its blocks' statements or graph
    /// members. Results of statements nested deeper are not checked: a use of
    /// those outside `body` would already break scoping.
    fn check_no_outside_references(&self, body: Body) -> Result<(), RewriteError> {
        self.check_no_outside_predecessors_within([body], None)?;

        let blocks: SmallVec<[Block; 4]> = match body {
            Body::Block(block) => SmallVec::from_slice(&[block]),
            Body::CFG(cfg) => cfg.blocks(self.stage).collect(),
            Body::DiGraph(_) | Body::UnGraph(_) => SmallVec::new(),
        };
        let mut inside = FxHashSet::from_iter([body]);
        let mut members: Vec<Statement> = Vec::new();
        for &block in &blocks {
            let info = self.live_block(block)?;
            for (index, &arg) in info.arguments.iter().enumerate() {
                if self.used_outside(arg.into(), &mut inside) {
                    return Err(RewriteError::BlockArgumentInUse { block, index });
                }
            }
            members.extend(self.block_statements(block));
        }
        let ports = match body {
            Body::DiGraph(graph) => {
                let info = self.live_digraph(graph)?;
                members.extend(info.members().map(|(stmt, _)| stmt));
                info.ports().to_vec()
            }
            Body::UnGraph(graph) => {
                let info = self.live_ungraph(graph)?;
                members.extend(info.members().map(|(stmt, _)| stmt));
                info.ports().to_vec()
            }
            Body::Block(_) | Body::CFG(_) => Vec::new(),
        };
        for port in ports {
            if self.used_outside(port.into(), &mut inside) {
                return Err(RewriteError::PortInUse(port));
            }
        }
        for stmt in members {
            let definition = &stmt.expect_info(self.stage).definition;
            if definition
                .results()
                .any(|&result| self.used_outside(result.into(), &mut inside))
            {
                return Err(RewriteError::StatementResultsInUse(stmt));
            }
        }
        Ok(())
    }

    /// Reject deleting `bodies` if a surviving block branches to a block
    /// they delete: one of their own blocks, or a block nested at any depth in
    /// the bodies of their statements or graph members.
    ///
    /// Edges from `except_edges_from` are not counted. This exception is
    /// needed when the edit erases or replaces that block's terminator: the
    /// terminator's branches go away with it, so they will not dangle.
    ///
    /// Returns the blocks the deletion removes.
    pub(in crate::rewrite) fn check_no_outside_predecessors_within(
        &self,
        bodies: impl IntoIterator<Item = Body>,
        except_edges_from: Option<Block>,
    ) -> Result<FxHashSet<Block>, RewriteError> {
        // Every block reached so far; all of them are deleted with `bodies`.
        let mut to_be_deleted: FxHashSet<Block> = FxHashSet::default();
        // `(block, pred)` edges whose `pred` was not yet in `to_be_deleted` when
        // `block` was reached. The walk may still reach `pred` later, so these
        // are only decided once it ends.
        let mut candidates: Vec<(Block, Block)> = Vec::new();
        let mut pending: Vec<Body> = bodies.into_iter().collect();
        // Reversed so the stack pops them in the order given.
        pending.reverse();
        while let Some(body) = pending.pop() {
            let members: Vec<Statement> = match body {
                Body::Block(block) => {
                    // Insert first, so a self-loop is never a candidate.
                    to_be_deleted.insert(block);
                    // A predecessor already reached is deleted too; skip it
                    // here so the candidate list holds only the few edges
                    // whose source the walk reaches later (back edges, edges
                    // between sibling bodies) or never (outside edges).
                    // Edges from `except_edges_from` are skipped too.
                    candidates.extend(
                        self.live_block(block)?
                            .predecessors
                            .iter()
                            .filter(|&&pred| {
                                Some(pred) != except_edges_from && !to_be_deleted.contains(&pred)
                            })
                            .map(|&pred| (block, pred)),
                    );
                    self.block_statements(block)
                }
                Body::CFG(cfg) => {
                    // Pushed in reverse so the stack pops them in list order:
                    // a forward edge's source is then reached first, and only
                    // back edges become candidates.
                    let blocks: SmallVec<[Block; 4]> = cfg.blocks(self.stage).collect();
                    pending.extend(blocks.into_iter().rev().map(Body::Block));
                    Vec::new()
                }
                Body::DiGraph(graph) => self
                    .live_digraph(graph)?
                    .members()
                    .map(|(stmt, _)| stmt)
                    .collect(),
                Body::UnGraph(graph) => self
                    .live_ungraph(graph)?
                    .members()
                    .map(|(stmt, _)| stmt)
                    .collect(),
            };
            // Reversed like a CFG's blocks, so nested bodies are popped in the
            // order their statements and fields list them.
            for stmt in members.into_iter().rev() {
                let bodies = bodies_of(&stmt.expect_info(self.stage).definition);
                pending.extend(bodies.into_iter().rev());
            }
        }
        // The walk is over, so `to_be_deleted` is complete: a candidate whose
        // predecessor is still missing from it is an edge from outside.
        match candidates
            .iter()
            .find(|(_, pred)| !to_be_deleted.contains(pred))
        {
            Some(&(block, pred)) => Err(RewriteError::BlockHasPredecessors { block, pred }),
            None => Ok(to_be_deleted),
        }
    }

    /// Whether some use of `value` lies outside every body in `inside`.
    fn used_outside(&self, value: SSAValue, inside: &mut FxHashSet<Body>) -> bool {
        value.get_info(self.stage).is_some_and(|info| {
            info.uses().iter().any(|&site| {
                let place = match site {
                    Use::StatementOperand { stmt, .. } => {
                        stmt.get_info(self.stage).and_then(|item| item.parent)
                    }
                    Use::DiGraphYield { graph, .. } => Some(StatementParent::DiGraph(graph)),
                };
                !place.is_some_and(|place| self.is_within(place, inside))
            })
        })
    }

    /// Tombstone `body` and everything nested in it.
    pub(in crate::rewrite) fn tombstone_body(&mut self, body: Body) {
        match body {
            Body::Block(block) => self.tombstone_block(block),
            Body::CFG(cfg) => {
                let mut current = cfg.get_info(self.stage).and_then(|item| item.blocks.head);
                while let Some(block) = current {
                    current = block.get_info(self.stage).and_then(|item| item.node.next);
                    self.tombstone_block(block);
                }
                let _ = self.stage.nodes.cfgs.delete(cfg);
            }
            Body::DiGraph(graph) => self.tombstone_digraph(graph),
            Body::UnGraph(graph) => self.tombstone_ungraph(graph),
        }
    }
}
