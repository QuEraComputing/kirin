use kirin_demand::DemandedValues;
use kirin_ir::{
    Block, Dialect, GetInfo, HasCallableBody, RewriteError, Rewriter, SSAValue, StageInfo,
    Statement, YieldsIntoResults,
};

use super::DeadCodeElimination;

/// The edits that drop the dead, unused results of an operation whose
/// results come from its bodies' yields.
struct Shrink<L> {
    /// The indices of the dropped results, ascending.
    dropped: Vec<usize>,
    /// The operation without them.
    replacement: L,
    /// Each body's yield, and the yield without the dropped values, as a tuple.
    yields: Vec<(Statement, L)>,
    /// The bodies, whose arguments from `first_carried` on pair with results.
    bodies: Vec<Block>,
    first_carried: Option<usize>,
}

impl<L> DeadCodeElimination<L>
where
    L: Dialect + HasCallableBody + YieldsIntoResults,
{
    /// Erase the undemanded statements in the bodies of `stmt`. If `stmt`'s
    /// results come from its bodies' yields, also drop each undemanded,
    /// unused result, with what is paired with it.
    pub(super) fn erase_in_statement(
        rewriter: &mut Rewriter<'_, L>,
        demanded: &DemandedValues,
        stmt: Statement,
    ) -> Result<(), RewriteError> {
        // `stmt` drops no results if its results do not come from yields or
        // all of them are demanded or used; then only its bodies are cleaned.
        let Some(shrink) = Self::shrink(rewriter.stage(), demanded, stmt) else {
            return Self::erase_in_bodies_of(rewriter, demanded, stmt);
        };
        // Shorten the yields first, so cleaning the bodies erases the values
        // they no longer return.
        for (yield_stmt, definition) in shrink.yields {
            rewriter.replace_statement(yield_stmt, definition)?;
        }
        Self::erase_in_bodies_of(rewriter, demanded, stmt)?;
        // `shrink` dropped only unused results.
        rewriter.replace_with_fewer_results(stmt, shrink.replacement, &shrink.dropped)?;
        // Cleaning the bodies erased the users of the carried arguments.
        if let Some(first) = shrink.first_carried {
            for &body in &shrink.bodies {
                for &index in shrink.dropped.iter().rev() {
                    rewriter.erase_unused_block_arg(body, first + index)?;
                }
            }
        }
        Ok(())
    }

    /// Plan the edits that drop the dead, unused results of `stmt`, or return
    /// `None` if it has none or its results do not come from its bodies'
    /// yields.
    fn shrink(
        stage: &StageInfo<L>,
        demanded: &DemandedValues,
        stmt: Statement,
    ) -> Option<Shrink<L>> {
        let definition = stmt.expect_info(stage).definition();
        let bodies: Vec<Block> = definition.blocks().copied().collect();
        let first_carried = definition.first_carried_arg();
        // A carried value stays if a body still needs it.
        let carried_dead = |index: usize| {
            first_carried.is_none_or(|first| {
                bodies.iter().all(|body| {
                    body.expect_info(stage)
                        .arguments()
                        .get(first + index)
                        .is_some_and(|&arg| !demanded.is_demanded(SSAValue::from(arg)))
                })
            })
        };
        // The results' users come after `stmt`, so the walk has already erased
        // those it can; a result still used stays.
        let unused = |value: SSAValue| {
            value
                .get_info(stage)
                .is_none_or(|info| info.uses().is_empty())
        };
        // A result goes if it is needed neither after `stmt` (demanded or
        // used) nor, for a loop, inside it, where each body gets the result's
        // value back as an argument.
        let dropped: Vec<usize> = definition
            .results()
            .enumerate()
            .filter(|&(index, &result)| {
                let value = SSAValue::from(result);
                !demanded.is_demanded(value) && unused(value) && carried_dead(index)
            })
            .map(|(index, _)| index)
            .collect();
        if dropped.is_empty() {
            return None;
        }
        let replacement = definition.without_results(&dropped)?;
        let yields = bodies
            .iter()
            .map(|body| {
                let yield_stmt = body.terminator(stage)?;
                let shortened = yield_stmt
                    .expect_info(stage)
                    .definition()
                    .without_yielded(&dropped)?;
                Some((yield_stmt, shortened))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Shrink {
            dropped,
            replacement,
            yields,
            bodies,
            first_carried,
        })
    }
}
