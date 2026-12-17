use kirin_ir::{Block, CompileStage, Product};

use crate::{
    BlockQueries, EnvIndex, Frame, FrameEffect, InterpreterError, SparseForwardInterp,
    StatementDispatch,
};

use super::block_cursor::BlockCursor;
use super::{CallRequest, Completion};

/// Representation walker for exactly one [`Block`]: bind its parameters,
/// run its statements in order, and surface the exit through the
/// [`Completion`] protocol — `Return` as
/// [`Returned`](Completion::Returned), `Yield` as
/// [`Yielded`](Completion::Yielded).
///
/// Traversal mechanics only. A `BlockFrame` does not own an activation, is
/// not a call boundary, and does not know whether it is a callable function
/// body ([`CallFrame`](crate::CallFrame) → `BlockFrame`) or a nested structured-operation body
/// (dialect frame → `BlockFrame`): the parent frame defines the role and
/// interprets the completion. CFG transitions (`Jump`/`Branch`) are rejected
/// — a single block owns no CFG edges; multi-block traversal is
/// [`CFGFrame`](super::CFGFrame)'s job.
pub struct BlockFrame<V, E> {
    cursor: BlockCursor<V>,
    _marker: std::marker::PhantomData<fn() -> E>,
}

impl<V, E> BlockFrame<V, E>
where
    V: Clone,
    E: From<InterpreterError>,
{
    /// Walk `block`, binding `args` to its parameters on the first step.
    /// Pure construction — needs no engine access, so a dialect frame can
    /// build one as plain values.
    pub fn new(stage: CompileStage, index: EnvIndex, block: Block, args: Product<V>) -> Self {
        Self {
            cursor: BlockCursor::new(stage, index, block, args),
            _marker: std::marker::PhantomData,
        }
    }
}

impl<I, F, V, E> Frame<I, F> for BlockFrame<V, E>
where
    I: BlockQueries<Value = V, Error = E> + StatementDispatch + SparseForwardInterp<Frame = F>,
    F: From<CallRequest<V>>,
    V: Clone,
    E: From<InterpreterError>,
{
    type Completion = Completion<V>;

    /// Execute straight-line statements until a suspension or block exit.
    fn step_into(mut self, interp: &mut I) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        Ok(self.cursor.run(interp, false)?.map_next(|()| self))
    }

    /// A child finished without a payload (its results are already in the
    /// shared activation, e.g. a returned call): resume at the advanced
    /// cursor.
    fn resume_done_into(self, _interp: &mut I) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        Ok(FrameEffect::Continue(self))
    }

    /// A child bubbled a completion: a pushed frame's values land in the
    /// push's result slots; a `Returned` keeps bubbling toward the nearest
    /// [`CallFrame`](crate::CallFrame) (this frame owns no activation to free).
    fn resume_into(
        mut self,
        completion: Completion<V>,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        match completion {
            Completion::Finished(values) | Completion::Yielded(values) => {
                self.cursor.write_child_results(interp, values)?;
                Ok(FrameEffect::Continue(self))
            }
            Completion::Returned(values) => Ok(FrameEffect::Complete(Completion::Returned(values))),
        }
    }
}
