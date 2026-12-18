//! Which slots a finalization derives: past the sealed ones, when a session
//! only added IR.

use crate::arena::Id;
use crate::{BlockParent, Dialect, StageInfo, StatementParent};

/// Where derivation starts in each arena that mirrors read or write.
///
/// Every slot below these marks is sealed and unchanged since its mirrors
/// were derived, all by the same derivation, and no new item names an older
/// container, so the older
/// mirrors only gain what new items add to them. No sealed item names a slot
/// past the marks either: a session whose derivation finds a dangling
/// reference is rolled back. A full derivation starts at zero everywhere.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Since {
    pub(super) ssas: usize,
    pub(super) statements: usize,
    pub(super) blocks: usize,
    pub(super) cfgs: usize,
    pub(super) digraphs: usize,
    pub(super) ungraphs: usize,
}

impl Since {
    /// Where an unchecked finalization of `stage` may start: past every
    /// sealed slot, if one derivation sealed all six arenas, none of their
    /// sealed slots was written, and every new statement and block sits in a
    /// new container (or none). Otherwise everywhere at zero.
    ///
    /// The derivation check catches arenas put together from different
    /// stages, or from copies taken at different times, through
    /// `DerefMut`: each arena's seal is clean, but the mirrors in one do not
    /// describe the IR in another.
    ///
    /// Costs the number of new statements and blocks.
    pub(crate) fn incremental<L: Dialect>(stage: &StageInfo<L>) -> Self {
        let nodes = &stage.nodes;
        let derivation = stage.ssa_arena().derivation();
        let one_derivation = [
            nodes.statements.derivation(),
            nodes.blocks.derivation(),
            nodes.cfgs.derivation(),
            nodes.digraphs.derivation(),
            nodes.ungraphs.derivation(),
        ]
        .iter()
        .all(|&other| other == derivation);
        if !one_derivation {
            return Self::default();
        }
        let marks = (
            stage.ssa_arena().unwritten_sealed(),
            nodes.statements.unwritten_sealed(),
            nodes.blocks.unwritten_sealed(),
            nodes.cfgs.unwritten_sealed(),
            nodes.digraphs.unwritten_sealed(),
            nodes.ungraphs.unwritten_sealed(),
        );
        let (
            Some(ssas),
            Some(statements),
            Some(blocks),
            Some(cfgs),
            Some(digraphs),
            Some(ungraphs),
        ) = marks
        else {
            return Self::default();
        };
        let since = Self {
            ssas,
            statements,
            blocks,
            cfgs,
            digraphs,
            ungraphs,
        };
        let new = |id: Id, mark: usize| id.raw() >= mark;
        let statements_in_new_containers = nodes.statements.items[statements..]
            .iter()
            .filter(|item| !item.deleted())
            .all(|item| match item.parent {
                Some(StatementParent::Block(block)) => new(block.into(), blocks),
                Some(StatementParent::DiGraph(graph)) => new(graph.into(), digraphs),
                Some(StatementParent::UnGraph(graph)) => new(graph.into(), ungraphs),
                Some(StatementParent::Module(_)) | None => true,
            });
        let blocks_in_new_cfgs = nodes.blocks.items[blocks..]
            .iter()
            .filter(|item| !item.deleted())
            .all(|item| match item.parent {
                Some(BlockParent::CFG(cfg)) => new(cfg.into(), cfgs),
                Some(BlockParent::Statement(_)) | None => true,
            });
        if statements_in_new_containers && blocks_in_new_cfgs {
            since
        } else {
            Self::default()
        }
    }
}
