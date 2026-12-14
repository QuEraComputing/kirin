use std::marker::PhantomData;

use kirin_database::{AnalysisCache, Requirement};
use kirin_demand::{DemandedValues, StageDemand};
use kirin_ir::{
    Block, CFG, CompileStage, Dialect, GetInfo, HasCallableBody, RewriteError, Rewriter, SSAValue,
    StageInfo, Statement, YieldsIntoResults,
};

use crate::Pass;

/// Dead-code elimination from strong demand: erases the statements, block
/// arguments and structured-op results nothing needs.
///
/// A value is dead if [`StageDemand<L>`] does not demand it. The pass erases
/// every pure, non-terminator statement whose results are all dead and
/// unused; removes each dead argument of a CFG block other than the entry,
/// together with the operand every incoming edge passes for it; and drops
/// each dead, unused result of an operation whose results come from its
/// bodies' yields ([`YieldsIntoResults`]), together with the yielded values,
/// initial values and body arguments paired with it. A loop-carried value is
/// dropped only if its body argument is dead too.
///
/// Block arguments are removed on the analysis's word alone: their users can
/// feed back into them around a loop, so the pass cannot wait for them to
/// become unused. If a use the pass does not remove remains (a demand rule
/// missed one), the pass fails with the rewriter's error.
///
/// Users are erased before what they use: the blocks of a CFG are walked
/// bottom up (in postorder), each block from its end, and the bodies nested
/// in a statement before the statement. One run erases everything it can:
/// demand is computed once, and erasing values nothing demands does not
/// change what is demanded.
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
/// - The arguments of a CFG's entry block are kept: for a function they are
///   its parameters, and removing one would change every call.
/// - The demand analysis does not demand the arguments of an impure call
///   whose results are all unused (#955), so the pass fails on a block
///   argument or loop-carried value that only such a call uses.
/// - A kept call can pass a value its callee does not need, which is then
///   not demanded. If that value is a block argument or loop-carried value,
///   the pass removes it while the call still reads it, and fails: the call
///   cannot drop the argument.
/// - The demand analysis rejects functions with a graph body, so the pass
///   fails on a stage holding one, and it does not clean graph bodies nested
///   in a function.
/// - A structured operation whose results are all dropped stays, with empty
///   yields: `scf.if` and `scf.for` are not pure, so the pass does not erase
///   them, and their condition or bounds stay demanded.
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
    L: Dialect + HasCallableBody + YieldsIntoResults + 'static,
{
    type Output = ();
    type Error = RewriteError;

    fn requires(&self, stage: CompileStage) -> Vec<Requirement> {
        vec![Requirement::of::<StageDemand<L>>(stage)]
    }

    fn run(
        &mut self,
        stage: CompileStage,
        rewriter: &mut Rewriter<'_, L>,
        analyses: &AnalysisCache,
    ) -> Result<(), RewriteError> {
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
        for definition in definitions {
            Self::erase_in_bodies_of(rewriter, &demanded, definition)?;
        }
        Ok(())
    }
}

impl<L> DeadCodeElimination<L>
where
    L: Dialect + HasCallableBody + YieldsIntoResults,
{
    /// Erase what is dead in the `Block` and `CFG` bodies of `stmt`, and in
    /// the bodies nested in those.
    pub(super) fn erase_in_bodies_of(
        rewriter: &mut Rewriter<'_, L>,
        demanded: &DemandedValues,
        stmt: Statement,
    ) -> Result<(), RewriteError> {
        let definition = stmt.expect_info(rewriter.stage()).definition();
        let blocks: Vec<Block> = definition.blocks().copied().collect();
        let cfgs: Vec<CFG> = definition.cfgs().copied().collect();
        for block in blocks {
            Self::erase_in_block(rewriter, demanded, block)?;
        }
        for cfg in cfgs {
            Self::erase_in_cfg(rewriter, demanded, cfg)?;
        }
        Ok(())
    }

    /// Erase the dead statements of `block`, walking it from its end, and
    /// shrink the structured operations in it.
    pub(super) fn erase_in_block(
        rewriter: &mut Rewriter<'_, L>,
        demanded: &DemandedValues,
        block: Block,
    ) -> Result<(), RewriteError> {
        let mut current = block.last_statement(rewriter.stage());
        while let Some(stmt) = current {
            current = block.previous_statement(rewriter.stage(), stmt);
            let nested_callable = stmt
                .expect_info(rewriter.stage())
                .definition()
                .callable_body()
                .is_some();
            if !nested_callable {
                Self::erase_in_statement(rewriter, demanded, stmt)?;
            }
            if Self::is_dead(rewriter.stage(), demanded, stmt) {
                rewriter.erase_statement(stmt)?;
            }
        }
        Ok(())
    }

    /// Check whether `stmt` is pure, is not a terminator, and has no result
    /// that is demanded or used.
    fn is_dead(stage: &StageInfo<L>, demanded: &DemandedValues, stmt: Statement) -> bool {
        let definition = stmt.expect_info(stage).definition();
        !definition.is_terminator()
            && definition.is_pure()
            && definition.results().all(|&result| {
                let value = SSAValue::from(result);
                !demanded.is_demanded(value) && value.expect_info(stage).uses().is_empty()
            })
    }
}
