use std::collections::{HashMap, HashSet};

use kirin_demand::DemandedValues;
use kirin_ir::{
    Block, CFG, Dialect, GetInfo, HasCallableBody, RewriteError, Rewriter, SSAValue, StageInfo,
    Statement, YieldsIntoResults,
};

use super::DeadCodeElimination;

impl<L> DeadCodeElimination<L>
where
    L: Dialect + HasCallableBody + YieldsIntoResults,
{
    /// Erase what is dead in `cfg`: shorten the edges into dead block
    /// arguments, walk the blocks backwards (each from its end, the last
    /// block in reverse postorder first) so users come before what they use,
    /// then remove those arguments.
    pub(super) fn erase_in_cfg(
        rewriter: &mut Rewriter<'_, L>,
        demanded: &DemandedValues,
        cfg: CFG,
    ) -> Result<(), RewriteError> {
        let order = Self::reverse_postorder(rewriter.stage(), cfg);
        let dead_args = Self::dead_block_args(rewriter.stage(), demanded, cfg);
        Self::shorten_edges(rewriter, cfg, &dead_args)?;
        // A value is used only in blocks it dominates, which come after its
        // block in reverse postorder.
        for &block in order.iter().rev() {
            Self::erase_in_block(rewriter, demanded, block)?;
        }
        for (block, indices) in dead_args {
            for &index in indices.iter().rev() {
                rewriter.erase_unused_block_arg(block, index)?;
            }
        }
        Ok(())
    }

    /// Return the dead arguments, ascending, of each block of `cfg` but the
    /// entry. A block is skipped if an edge into it passes no operand list.
    fn dead_block_args(
        stage: &StageInfo<L>,
        demanded: &DemandedValues,
        cfg: CFG,
    ) -> HashMap<Block, Vec<usize>> {
        cfg.blocks(stage)
            // The entry's arguments come from outside the CFG (for a function,
            // from every call), not from edges this pass can shorten.
            .skip(1)
            .filter_map(|block| {
                let info = block.expect_info(stage);
                let undemanded_args: Vec<usize> = info
                    .arguments()
                    .iter()
                    .enumerate()
                    .filter(|&(_, &arg)| !demanded.is_demanded(SSAValue::from(arg)))
                    .map(|(index, _)| index)
                    .collect();
                // Removing an argument also removes the operand each incoming
                // edge passes for it, so every edge into `block` must expose
                // its operand list (`BranchOp` may give `None`).
                let editable = info.predecessors().iter().all(|pred| {
                    pred.terminator(stage).is_some_and(|terminator| {
                        let definition = terminator.expect_info(stage).definition();
                        definition
                            .successors()
                            .enumerate()
                            .filter(|(_, successor)| successor.target() == block)
                            .all(|(index, _)| definition.successor_operands(index).is_some())
                    })
                });
                (!undemanded_args.is_empty() && editable).then_some((block, undemanded_args))
            })
            .collect()
    }

    /// Remove the operands the edges of `cfg` pass for dead block arguments.
    fn shorten_edges(
        rewriter: &mut Rewriter<'_, L>,
        cfg: CFG,
        dead_args: &HashMap<Block, Vec<usize>>,
    ) -> Result<(), RewriteError> {
        if dead_args.is_empty() {
            return Ok(());
        }
        let stage = rewriter.stage();
        let terminators: Vec<Statement> = cfg
            .blocks(stage)
            .filter_map(|block| block.terminator(stage))
            .collect();
        for terminator in terminators {
            let mut definition = terminator
                .expect_info(rewriter.stage())
                .definition()
                .clone();
            let targets: Vec<Block> = definition
                .successors()
                .map(|successor| successor.target())
                .collect();
            let mut changed = false;
            for (index, target) in targets.into_iter().enumerate() {
                let Some(dead) = dead_args.get(&target) else {
                    continue;
                };
                let operands = definition
                    .successor_operands_mut(index)
                    .expect("`dead_block_args` checked every edge into `target`");
                for &arg in dead.iter().rev() {
                    if arg < operands.len() {
                        operands.remove(arg);
                    }
                }
                changed = true;
            }
            if changed {
                rewriter.replace_statement(terminator, definition)?;
            }
        }
        Ok(())
    }

    /// Return the blocks of `cfg` in reverse postorder from its entry, so a
    /// block comes after the blocks that dominate it, then the blocks the
    /// entry does not reach.
    fn reverse_postorder(stage: &StageInfo<L>, cfg: CFG) -> Vec<Block> {
        let blocks: Vec<Block> = cfg.blocks(stage).collect();
        let Some(&entry) = blocks.first() else {
            return Vec::new();
        };
        let successors = |block: Block| -> Vec<Block> {
            block
                .terminator(stage)
                .map(|terminator| {
                    terminator
                        .expect_info(stage)
                        .definition()
                        .successors()
                        .map(|successor| successor.target())
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut visited = HashSet::from([entry]);
        let mut postorder = Vec::with_capacity(blocks.len());
        // Each frame holds a block and the successors it has yet to visit.
        let mut stack = vec![(entry, successors(entry))];
        while let Some((block, pending)) = stack.last_mut() {
            if let Some(next) = pending.pop() {
                if visited.insert(next) {
                    stack.push((next, successors(next)));
                }
            } else {
                postorder.push(*block);
                stack.pop();
            }
        }
        postorder.reverse();
        postorder.extend(blocks.into_iter().filter(|block| !visited.contains(block)));
        postorder
    }
}
