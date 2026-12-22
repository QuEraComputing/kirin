use rustc_hash::{FxHashMap, FxHashSet};

use kirin_demand::DemandedValues;
use kirin_ir::{
    Block, CFG, Dialect, GetInfo, HasCallableBody, Incoming, RewriteError, Rewriter, SSAValue,
    StageInfo, Statement, YieldsIntoResults,
};

use super::DeadCodeElimination;

impl<L> DeadCodeElimination<L>
where
    L: Dialect + HasCallableBody + YieldsIntoResults,
{
    /// Erase what is dead in `cfg`: shorten the edges into dead block
    /// arguments, walk the blocks bottom up so users come before what they
    /// use, then remove those arguments.
    pub(super) fn erase_in_cfg(
        rewriter: &mut Rewriter<'_, L>,
        demanded: &DemandedValues,
        cfg: CFG,
    ) -> Result<(), RewriteError> {
        let bottom_up = Self::postorder(rewriter.stage(), cfg);
        let dead_args = Self::dead_block_args(rewriter.stage(), demanded, cfg);
        Self::shorten_edges(rewriter, cfg, &dead_args)?;
        // A value is used only in blocks it dominates, which come before its
        // block in postorder.
        for block in bottom_up {
            Self::erase_in_block(rewriter, demanded, block)?;
        }
        for (block, indices) in dead_args {
            for &index in indices.iter().rev() {
                rewriter.erase_block_arg(block, index, Incoming::Keep)?;
            }
        }
        Ok(())
    }

    /// Return the dead arguments, ascending, of each block of `cfg` but the
    /// entry.
    fn dead_block_args(
        stage: &StageInfo<L>,
        demanded: &DemandedValues,
        cfg: CFG,
    ) -> FxHashMap<Block, Vec<usize>> {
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
                (!undemanded_args.is_empty()).then_some((block, undemanded_args))
            })
            .collect()
    }

    /// Remove the operands the edges of `cfg` pass for dead block arguments.
    fn shorten_edges(
        rewriter: &mut Rewriter<'_, L>,
        cfg: CFG,
        dead_args: &FxHashMap<Block, Vec<usize>>,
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
            // Each edge into a block with dead arguments: (successor index,
            // the dead argument indices).
            let edges: Vec<(usize, &Vec<usize>)> = definition
                .successors()
                .enumerate()
                .filter_map(|(index, successor)| {
                    dead_args.get(&successor.target()).map(|dead| (index, dead))
                })
                .collect();
            if edges.is_empty() {
                continue;
            }
            for (index, dead) in edges {
                let operands = definition
                    .successor_operands_mut(index)
                    .expect("`BranchOp` gives every successor an operand list");
                for &arg in dead.iter().rev() {
                    operands.remove(arg);
                }
            }
            rewriter.replace_statement(terminator, definition)?;
        }
        Ok(())
    }

    /// Return the blocks of `cfg` bottom up: each block comes before the
    /// blocks that can branch to it, so users come before what they use.
    ///
    /// Blocks the entry does not reach come first, since they may use values
    /// from blocks it does.
    fn postorder(stage: &StageInfo<L>, cfg: CFG) -> Vec<Block> {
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
        // Append the blocks reachable from `root` and not yet visited to
        // `postorder`, in postorder, marking them visited.
        let walk = |root: Block, visited: &mut FxHashSet<Block>, postorder: &mut Vec<Block>| {
            visited.insert(root);
            // Each frame holds a block and the successors it has yet to visit.
            let mut stack = vec![(root, successors(root))];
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
        };
        let mut visited = FxHashSet::default();
        let mut reached = Vec::new();
        walk(entry, &mut visited, &mut reached);
        // Start a new walk at each block no walk has visited yet, so one the
        // entry does not reach, in list order. Each walk's blocks go after
        // those of the walks before it: a later walk can branch into blocks
        // an earlier walk visited, so its blocks may define values theirs use.
        let mut bottom_up = Vec::with_capacity(blocks.len());
        for &block in &blocks {
            if !visited.contains(&block) {
                walk(block, &mut visited, &mut bottom_up);
            }
        }
        bottom_up.extend(reached);
        bottom_up
    }
}
