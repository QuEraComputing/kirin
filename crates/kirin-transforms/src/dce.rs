use std::marker::PhantomData;

use kirin_database::{AnalysisCache, Requirement};
use kirin_demand::{DemandedValues, StageDemand};
use kirin_ir::{
    Block, CompileStage, Dialect, GetInfo, HasCallableBody, RewriteError, Rewriter, SSAValue,
    StageInfo, Statement,
};

use crate::Pass;

/// Dead-code elimination from strong demand: erases the statements nothing
/// needs.
///
/// A statement is erased if it is pure, is not a terminator, and none of its
/// results is demanded by [`StageDemand<L>`] or still used. Each block is
/// walked from its end, so a statement's users are erased before it, and the
/// bodies nested in a statement are cleaned before the statement itself. One
/// run erases everything it can: demand is computed once, and erasing values
/// nothing demands does not change what is demanded. [`run`](Pass::run)
/// returns how many statements it erased.
///
/// It cleans the bodies of every live specialization of the stage, since
/// [`StageDemand`] treats every function as an entry point. It does not enter
/// the body of a callable nested in a function, such as a lambda, which the
/// demand analysis does not analyze in place.
///
/// [`StageDemand<L>`] must be registered on the database.
///
/// # Limitations
///
/// - An undemanded value still used by a branch argument or a structured
///   body's yield is kept, since erasing its statement would leave the use
///   behind.
/// - The demand analysis rejects functions with a graph body, so the pass
///   fails on a stage holding one, and it does not clean graph bodies nested
///   in a function.
pub struct DeadCodeElimination<L>(PhantomData<fn() -> L>);

impl<L> DeadCodeElimination<L> {
    pub fn new() -> Self {
        Self(PhantomData)
    }
}

impl<L> Default for DeadCodeElimination<L> {
    fn default() -> Self {
        Self::new()
    }
}

impl<L> Pass<L> for DeadCodeElimination<L>
where
    L: Dialect + HasCallableBody + 'static,
{
    type Output = usize;
    type Error = RewriteError;

    fn requires(&self, stage: CompileStage) -> Vec<Requirement> {
        vec![Requirement::of::<StageDemand<L>>(stage)]
    }

    fn run(
        &mut self,
        stage: CompileStage,
        rewriter: &mut Rewriter<'_, L>,
        analyses: &AnalysisCache,
    ) -> Result<usize, RewriteError> {
        let demanded = analyses
            .get::<StageDemand<L>>(&stage)
            .expect("`requires` lists the stage's demand");
        let definitions: Vec<Statement> = rewriter
            .stage()
            .staged_function_arena()
            .iter()
            .flat_map(|function| function.specializations())
            .filter(|specialization| !specialization.is_invalidated())
            .map(|specialization| *specialization.definition())
            .collect();
        let mut erased = 0;
        for definition in definitions {
            erased += Self::erase_in_bodies_of(rewriter, &demanded, definition)?;
        }
        Ok(erased)
    }
}

impl<L> DeadCodeElimination<L>
where
    L: Dialect + HasCallableBody,
{
    /// Erase the dead statements in the `Block` and `CFG` bodies of `stmt`,
    /// and in the bodies nested in those.
    fn erase_in_bodies_of(
        rewriter: &mut Rewriter<'_, L>,
        demanded: &DemandedValues,
        stmt: Statement,
    ) -> Result<usize, RewriteError> {
        let stage = rewriter.stage();
        let definition = stmt.expect_info(stage).definition();
        let blocks: Vec<Block> = definition
            .blocks()
            .copied()
            .chain(definition.cfgs().flat_map(|cfg| cfg.blocks(stage)))
            .collect();
        let mut erased = 0;
        for block in blocks {
            erased += Self::erase_in_block(rewriter, demanded, block)?;
        }
        Ok(erased)
    }

    /// Erase the dead statements of `block`, walking it from its end.
    fn erase_in_block(
        rewriter: &mut Rewriter<'_, L>,
        demanded: &DemandedValues,
        block: Block,
    ) -> Result<usize, RewriteError> {
        let mut erased = 0;
        let mut current = block.last_statement(rewriter.stage());
        while let Some(stmt) = current {
            current = block.previous_statement(rewriter.stage(), stmt);
            let nested_callable = stmt
                .expect_info(rewriter.stage())
                .definition()
                .callable_body()
                .is_some();
            if !nested_callable {
                erased += Self::erase_in_bodies_of(rewriter, demanded, stmt)?;
            }
            if Self::is_dead(rewriter.stage(), demanded, stmt) {
                rewriter.erase_statement(stmt)?;
                erased += 1;
            }
        }
        Ok(erased)
    }

    /// Whether `stmt` is pure, is not a terminator, and has no result that is
    /// demanded or used.
    fn is_dead(stage: &StageInfo<L>, demanded: &DemandedValues, stmt: Statement) -> bool {
        let definition = stmt.expect_info(stage).definition();
        !definition.is_terminator()
            && definition.is_pure()
            && definition.results().all(|&result| {
                let value = SSAValue::from(result);
                !demanded.is_demanded(value)
                    && value
                        .get_info(stage)
                        .is_none_or(|info| info.uses().is_empty())
            })
    }
}
