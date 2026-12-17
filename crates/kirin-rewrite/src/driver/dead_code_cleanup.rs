use kirin_ir::walk::WalkOrder;
use kirin_ir::{
    Block, DiGraph, Dialect, GetInfo, OpEquivalence, Rewriter, SSAValue, StageInfo, Statement,
};

use super::rewrite_driver::owned_blocks;
use super::{DriverError, RewriteDriver};

impl<L: OpEquivalence, O: WalkOrder> RewriteDriver<'_, L, O> {
    /// Erase the statements left dead under `root`, and return how many
    /// were erased.
    ///
    /// A rule that replaces its root's results without erasing the root
    /// leaves it, and often its producers, behind with no uses. Erasing them
    /// after each sweep keeps later sweeps from walking and matching them
    /// again. This also removes dead statements no rule touched.
    ///
    /// A statement is dead if it is pure, is not a terminator, and none of
    /// its results is used. Bodies nested in a statement are cleaned before
    /// the statement itself, and erasing a dead statement can only make its
    /// operands' producers dead, so each body is cleaned in one pass, except
    /// as noted for a `DiGraph`:
    ///
    /// - a block is walked from its end, so producers come after their users;
    /// - a `DiGraph` is searched from its sinks, the members whose results
    ///   are unused, back through their producers. The dead members it finds
    ///   are then erased together. A producer used only from inside a dead
    ///   member's nested body is left for the next sweep's cleanup.
    ///
    /// `UnGraph` bodies are not cleaned, by design: their nodes consume wires
    /// but are not consumed, so there is no "unused" to test.
    pub(super) fn clean_up_dead_code(
        rewriter: &mut Rewriter<'_, L>,
        root: Statement,
    ) -> Result<usize, DriverError> {
        erase_dead_nested_in(rewriter, root)
    }
}

/// Erase the dead statements in the `Block`, `CFG` and `DiGraph` bodies of
/// `stmt`, and in the bodies nested in those.
fn erase_dead_nested_in<L: Dialect>(
    rewriter: &mut Rewriter<'_, L>,
    stmt: Statement,
) -> Result<usize, DriverError> {
    let Some(info) = stmt.get_info(rewriter.stage()) else {
        return Ok(0);
    };
    let digraphs: Vec<DiGraph> = info.definition().digraphs().copied().collect();
    let blocks = owned_blocks(rewriter.stage(), stmt);

    let mut erased = 0;
    for block in blocks {
        erased += erase_dead_in_block(rewriter, block)?;
    }
    for graph in digraphs {
        erased += erase_dead_in_digraph(rewriter, graph)?;
    }
    Ok(erased)
}

/// Erase the dead statements of `block`, walking it from its end.
fn erase_dead_in_block<L: Dialect>(
    rewriter: &mut Rewriter<'_, L>,
    block: Block,
) -> Result<usize, DriverError> {
    let mut erased = 0;
    let mut current = block.last_statement(rewriter.stage());
    while let Some(stmt) = current {
        let previous = block.previous_statement(rewriter.stage(), stmt);
        erased += erase_dead_nested_in(rewriter, stmt)?;
        if is_dead(rewriter.stage(), stmt) {
            erase(rewriter, stmt)?;
            erased += 1;
        }
        current = previous;
    }
    Ok(erased)
}

/// Erase the dead members of `graph` in one batch, after finding them from
/// its sinks without editing the IR, in O(members + edges).
///
/// A use from inside a dead member's nested body is not counted down. Its
/// producer is erased by the next sweep's cleanup.
fn erase_dead_in_digraph<L: Dialect>(
    rewriter: &mut Rewriter<'_, L>,
    graph: DiGraph,
) -> Result<usize, DriverError> {
    let members: Vec<Statement> = graph
        .get_info(rewriter.stage())
        .map(|info| info.nodes().collect())
        .unwrap_or_default();

    let mut erased = 0;
    for &member in &members {
        erased += erase_dead_nested_in(rewriter, member)?;
    }

    let stage = rewriter.stage();
    let Some(info) = graph.view(stage) else {
        return Ok(erased);
    };
    // The dense order is stable while the view is borrowed.
    let index_of = |member| info.member_index(member).expect("a member of the graph");
    let mut uses_left = vec![0; members.len()];
    let mut worklist = Vec::new();
    for &member in &members {
        let uses = use_count(stage, member);
        uses_left[index_of(member)] = uses;
        if uses == 0 {
            worklist.push(member);
        }
    }
    // A member found dead takes one off the count of each member producing
    // one of its operands. A member whose count reaches 0 is queued, so
    // each is queued at most once.
    let mut dead = Vec::new();
    while let Some(node) = worklist.pop() {
        let definition = node.expect_info(stage).definition();
        if definition.is_terminator() || !definition.is_pure() {
            continue;
        }
        dead.push(node);
        for producer in info.predecessors(node) {
            let left = &mut uses_left[index_of(producer)];
            *left -= 1;
            if *left == 0 {
                worklist.push(producer);
            }
        }
    }

    // The statement owning the graph: no one member is to blame.
    let owner = info.parent();
    rewriter
        .erase_digraph_members(graph, &dead)
        .map_err(|error| DriverError::DeadCode {
            stmt: owner.unwrap_or(dead[0]),
            error,
        })?;
    Ok(erased + dead.len())
}

/// The number of uses of `stmt`'s results.
fn use_count<L: Dialect>(stage: &StageInfo<L>, stmt: Statement) -> usize {
    stmt.expect_info(stage)
        .definition()
        .results()
        .filter_map(|&result| SSAValue::from(result).get_info(stage))
        .map(|value| value.uses().len())
        .sum()
}

fn erase<L: Dialect>(rewriter: &mut Rewriter<'_, L>, stmt: Statement) -> Result<(), DriverError> {
    rewriter
        .erase_statement(stmt)
        .map_err(|error| DriverError::DeadCode { stmt, error })
}

fn is_dead<L: Dialect>(stage: &StageInfo<L>, stmt: Statement) -> bool {
    // `None` for an erased statement: lookups only return live ones.
    let Some(info) = stmt.get_info(stage) else {
        return false;
    };
    let definition = info.definition();
    !definition.is_terminator() && definition.is_pure() && use_count(stage, stmt) == 0
}
