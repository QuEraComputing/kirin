use std::collections::HashSet;

use smallvec::SmallVec;

use crate::arena::Id;
use crate::{Block, Dialect, StageInfo, Statement, StatementParent};

use crate::derived::compare::multiset_eq;
use crate::derived::error::{Finding, Mismatch};
use crate::derived::{Since, SlotMap};

/// The expected contents of every [`BlockInfo::predecessors`](crate::BlockInfo)
/// list derivation covers.
pub(in crate::derived) struct PredecessorMap {
    /// The full lists of the blocks derivation covers.
    lists: SlotMap<Block, SmallVec<[Block; 4]>>,
    /// New predecessors of older blocks, as `(target, source)` in derivation
    /// order. Their installed lists already hold every older predecessor.
    older: Vec<(Block, Block)>,
}

/// Compute the reverse control-flow index from authoritative successor
/// references, scanning the statements from `since` on.
///
/// Successor references carried by terminators are the authoritative forward
/// edges. A non-terminator carrying successors is reported as
/// [`Finding::NonTerminatorSuccessor`] and contributes no edges.
pub(in crate::derived) fn derive<L: Dialect>(
    stage: &StageInfo<L>,
    since: Since,
    findings: &mut Vec<Finding>,
) -> PredecessorMap {
    let mut table = PredecessorMap {
        lists: SlotMap::since(&stage.nodes.blocks, since.blocks),
        older: Vec::new(),
    };
    // Every source block a scanned statement sits in is covered too, so no
    // `(source, target)` pair recorded here was recorded before.
    let mut seen: HashSet<(Block, Block)> = HashSet::new();

    let statements = stage.nodes.statements.items.iter().enumerate();
    for (raw, item) in statements.skip(since.statements) {
        if item.deleted() {
            continue;
        }
        let stmt = Statement::from(Id::from_raw(raw));
        let Some(StatementParent::Block(source)) = item.parent else {
            // Outside a block a successor contributes no edge, but it must
            // still name a live block.
            for successor in item.definition.successors() {
                let target = successor.target();
                if stage.nodes.blocks.get(target).is_none() {
                    findings.push(Finding::DanglingSuccessor { stmt, target });
                }
            }
            continue;
        };

        // Only a terminator transfers control; successors anywhere else are
        // reported and contribute no edges.
        if !item.definition.is_terminator() {
            if item.definition.successors().next().is_some() {
                findings.push(Finding::NonTerminatorSuccessor { stmt });
            }
            continue;
        }

        for successor in item.definition.successors() {
            let target = successor.target();
            if stage.nodes.blocks.get(target).is_none() {
                findings.push(Finding::DanglingSuccessor { stmt, target });
                continue;
            }

            // Multiple successor edges from one source block to the same target still
            // represent one predecessor, so `(source, target)` pairs are recorded once.
            if seen.insert((source, target)) {
                match table.lists.get_mut(target) {
                    Some(predecessors) => predecessors.push(source),
                    None => table.older.push((target, source)),
                }
            }
        }
    }

    table
}

impl PredecessorMap {
    /// Write the derived index into the stage. Finalization only. New
    /// sources come after older ones in arena order, so they are appended.
    pub(in crate::derived) fn install<L: Dialect>(self, stage: &mut StageInfo<L>) {
        let Self { lists, older } = self;
        let items = &mut stage.nodes.blocks.items;
        assert!(lists.base() + lists.len() == items.len());
        let base = lists.base();
        for (item, predecessors) in items.iter_mut().skip(base).zip(lists.into_iter()) {
            item.predecessors = predecessors;
        }
        for (target, source) in older {
            items[Id::from(target).raw()].predecessors.push(source);
        }
    }

    /// Compare the installed lists with this derivation, appending one
    /// [`Mismatch`] per disagreeing block. Never writes to the stage.
    pub(in crate::derived) fn verify<L: Dialect>(
        &self,
        stage: &StageInfo<L>,
        out: &mut Vec<Mismatch>,
    ) {
        for (raw, item) in stage.nodes.blocks.items.iter().enumerate() {
            if item.deleted() {
                continue;
            }
            let block = Block::from(Id::from_raw(raw));
            let derived: &[Block] = self
                .lists
                .get(block)
                .map_or(&[], |blocks| blocks.as_slice());
            if !multiset_eq(&item.predecessors, derived) {
                out.push(Mismatch::Predecessors {
                    block,
                    installed: item.predecessors.to_vec(),
                    derived: derived.to_vec(),
                });
            }
        }
    }
}
