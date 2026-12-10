use std::error::Error;

use kirin_database::{AnalysisCache, Database, Requirement, RunPassError};
use kirin_ir::{CompileStage, Dialect, HasStageInfo, Rewriter, StageMeta};

/// A transformation of one stage of language `L`.
///
/// A pass lists the analyses it reads in [`requires`](Self::requires). The
/// database computes the ones not cached, then [`run`](Self::run) edits the
/// stage with every result at hand; [`run_on`](Self::run_on) does both. Each
/// required analysis must be [registered](Database::register) on the
/// database beforehand, or `run_on` fails before the stage is touched.
pub trait Pass<L: Dialect> {
    /// What a successful run returns.
    type Output;
    /// Why the pass failed.
    type Error: Error + Send + Sync + 'static;

    /// The analyses [`run`](Self::run) reads on `stage`.
    fn requires(&self, stage: CompileStage) -> Vec<Requirement>;

    /// Edit `stage` through `rewriter`. `analyses` holds every result
    /// [`requires`](Self::requires) lists, computed on the stage as it was
    /// before this run.
    fn run(
        &mut self,
        stage: CompileStage,
        rewriter: &mut Rewriter<'_, L>,
        analyses: &AnalysisCache,
    ) -> Result<Self::Output, Self::Error>;

    /// Compute what [`requires`](Self::requires) lists, then
    /// [`run`](Self::run) on `stage` of `db`, through
    /// [`Database::run_pass`].
    fn run_on<S>(
        &mut self,
        db: &mut Database<S>,
        stage: CompileStage,
    ) -> Result<Self::Output, RunPassError>
    where
        S: StageMeta + HasStageInfo<L>,
        Self: Sized,
    {
        let requires = self.requires(stage);
        db.run_pass(stage, requires, |rewriter, analyses| {
            self.run(stage, rewriter, analyses)
        })
    }
}
