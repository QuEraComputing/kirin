use kirin_ir::{CFG, CompileStage, Product};

use crate::{
    CFGQueries, EnvIndex, Frame, FrameEffect, InterpreterError, SparseForwardInterp,
    StatementDispatch,
};

use super::block_cursor::BlockCursor;
use super::{CallRequest, Completion};

/// Representation walker for a [`CFG`]: enter the entry block, run
/// statements, follow `Jump` edges between blocks (binding successor
/// arguments and resetting the cursor), and surface the exit through the
/// [`Completion`] protocol.
///
/// Traversal mechanics only. A `CFGFrame` does not own an activation, is not
/// a call boundary, and does not decide whether a `Return` belongs to a
/// function call — it completes [`Returned`](Completion::Returned) and lets
/// the completion bubble to the nearest [`CallFrame`](crate::CallFrame). An undecided concrete
/// `Branch` is an error (single-path execution); exploring branch
/// alternatives is the abstract engine's business.
pub struct CFGFrame<V, E> {
    state: State<V>,
    _marker: std::marker::PhantomData<fn() -> E>,
}

/// The entry arguments are consumed when the first block is resolved.
enum State<V> {
    Pending {
        stage: CompileStage,
        index: EnvIndex,
        cfg: CFG,
        args: Product<V>,
    },
    Active(BlockCursor<V>),
}

impl<V, E> CFGFrame<V, E>
where
    V: Clone,
    E: From<InterpreterError>,
{
    /// Walk `cfg` from its entry block, binding `args` to the entry block's
    /// parameters on the first step. Pure construction — needs no engine
    /// access.
    pub fn new(stage: CompileStage, index: EnvIndex, cfg: CFG, args: Product<V>) -> Self {
        Self {
            state: State::Pending {
                stage,
                index,
                cfg,
                args,
            },
            _marker: std::marker::PhantomData,
        }
    }
}

impl<I, F, V, E> Frame<I, F> for CFGFrame<V, E>
where
    I: CFGQueries<Value = V, Error = E> + StatementDispatch + SparseForwardInterp<Frame = F>,
    F: From<CallRequest<V>>,
    V: Clone,
    E: From<InterpreterError>,
{
    type Completion = Completion<V>;

    /// Execute straight-line statements until a suspension or block exit.
    fn step_into(mut self, interp: &mut I) -> Result<FrameEffect<Self, Completion<V>, F>, E> {
        let mut cursor = match self.state {
            State::Pending {
                stage,
                index,
                cfg,
                args,
            } => {
                let entry = interp
                    .cfg_entry(stage, cfg)?
                    .ok_or_else(|| E::from(InterpreterError::EmptyCFG))?;
                BlockCursor::new(stage, index, entry, args)
            }
            State::Active(cursor) => cursor,
        };
        let effect = cursor.run(interp, true)?;
        self.state = State::Active(cursor);
        Ok(effect.map_next(|()| self))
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
                let State::Active(cursor) = &mut self.state else {
                    return Err(E::from(InterpreterError::Custom(
                        "cfg frame resumed before entry",
                    )));
                };
                cursor.write_child_results(interp, values)?;
                Ok(FrameEffect::Continue(self))
            }
            Completion::Returned(values) => Ok(FrameEffect::Complete(Completion::Returned(values))),
        }
    }
}
