//! Checking the links nothing is derived from: what defines each value and
//! which statement owns each body.

use crate::arena::Id;
use crate::{
    Block, BlockParent, CFG, DiGraph, Dialect, PortParent, SSAKind, SSAValue, StageInfo, UnGraph,
};

use super::{DanglingParent, Finding, Since};

/// Report every value from `since` on whose kind names a statement, block or
/// graph that is not live, and every body from `since` on whose parent
/// statement is not live. A session that changes an older value's kind or
/// an older body's parent writes it, which makes `since` start at zero, so
/// those are checked too.
pub(super) fn check<L: Dialect>(stage: &StageInfo<L>, since: Since, findings: &mut Vec<Finding>) {
    let nodes = &stage.nodes;
    let statement_live = |stmt| nodes.statements.get(stmt).is_some();

    for (raw, item) in stage.ssas.items.iter().enumerate().skip(since.ssas) {
        if item.deleted() {
            continue;
        }
        let Some(info) = item.data.as_ref() else {
            continue;
        };
        let kind = *info.kind();
        let live = match kind {
            SSAKind::Result(stmt, _) => statement_live(stmt),
            SSAKind::BlockArgument(block, _) => nodes.blocks.get(block).is_some(),
            SSAKind::Port(PortParent::DiGraph(graph), _) => nodes.digraphs.get(graph).is_some(),
            SSAKind::Port(PortParent::UnGraph(graph), _) => nodes.ungraphs.get(graph).is_some(),
        };
        if !live {
            let value = SSAValue::from(Id::from_allocated(raw));
            findings.push(Finding::DanglingOwner { value, kind });
        }
    }

    let mut dangling = |finding| findings.push(Finding::DanglingParent(finding));
    for (raw, item) in nodes.blocks.items.iter().enumerate().skip(since.blocks) {
        if let (false, Some(BlockParent::Statement(parent))) = (item.deleted(), item.parent)
            && !statement_live(parent)
        {
            let block = Block::from(Id::from_allocated(raw));
            dangling(DanglingParent::BlockOfStatement { block, parent });
        }
    }
    for (raw, item) in nodes.cfgs.items.iter().enumerate().skip(since.cfgs) {
        if let (false, Some(parent)) = (item.deleted(), item.parent)
            && !statement_live(parent)
        {
            let cfg = CFG::from(Id::from_allocated(raw));
            dangling(DanglingParent::CFGOfStatement { cfg, parent });
        }
    }
    for (raw, item) in nodes.digraphs.items.iter().enumerate().skip(since.digraphs) {
        if let (false, Some(parent)) = (item.deleted(), item.parent)
            && !statement_live(parent)
        {
            let graph = DiGraph::from(Id::from_allocated(raw));
            dangling(DanglingParent::DiGraphOfStatement { graph, parent });
        }
    }
    for (raw, item) in nodes.ungraphs.items.iter().enumerate().skip(since.ungraphs) {
        if let (false, Some(parent)) = (item.deleted(), item.parent)
            && !statement_live(parent)
        {
            let graph = UnGraph::from(Id::from_allocated(raw));
            dangling(DanglingParent::UnGraphOfStatement { graph, parent });
        }
    }
}
