use kirin_ir::{Block, CompileStage, Product, SSAValue, Statement};

use super::{CallRequest, Completion};
use crate::core::frame::BlockBinding;
use crate::{
    BlockQueries, Env, EnvIndex, FrameEffect, InterpreterError, SSABinding, SparseForwardEffect,
    SparseForwardInterp, StatementDispatch,
};

/// Block-cursor mechanics shared by the block-shaped walkers
/// ([`BlockFrame`](super::BlockFrame) and [`CFGFrame`](super::CFGFrame)):
/// the current block, the statement cursor, lazily bound entry arguments,
/// and the result slots awaiting a pushed child's completion values.
///
/// Traversal state only — no environment ownership, no invocation role.
pub(super) struct BlockCursor<V> {
    stage: CompileStage,
    index: EnvIndex,
    block: Block,
    cursor: Option<Statement>,
    /// Entry arguments not yet bound. A frame built by a dialect frame is
    /// constructed without engine access — it binds on its first `step`, so
    /// construction needs no engine access.
    pending: Option<Product<V>>,
    /// Result slots awaiting a pushed child frame's completion values.
    resume_slots: Option<Product<SSAValue>>,
}

impl<V: Clone> BlockCursor<V> {
    pub(super) fn new(
        stage: CompileStage,
        index: EnvIndex,
        block: Block,
        args: Product<V>,
    ) -> Self {
        Self {
            stage,
            index,
            block,
            cursor: None,
            pending: Some(args),
            resume_slots: None,
        }
    }

    /// Run straight-line statements in place until the walker suspends or
    /// leaves this block. The enclosing frame supplies the parent via
    /// [`FrameEffect::map_next`] only at a suspension point.
    #[inline(always)]
    pub(super) fn run<I, F>(
        &mut self,
        interp: &mut I,
        allow_jumps: bool,
    ) -> Result<FrameEffect<(), Completion<V>, F>, I::Error>
    where
        I: BlockQueries<Value = V> + StatementDispatch + SparseForwardInterp<Frame = F>,
        I::Error: From<InterpreterError>,
        F: From<CallRequest<V>>,
    {
        if let Some(args) = self.pending.take() {
            self.enter_block(interp, self.block, &args)?;
        }

        while let Some(statement) = self.cursor {
            self.cursor = interp.next_statement(self.stage, self.block, statement)?;
            return match interp.run_statement(self.stage, statement, self.index)? {
                SparseForwardEffect::Next => continue,
                SparseForwardEffect::Jump(edge) if allow_jumps => {
                    self.enter_block(interp, edge.target, &edge.args)?;
                    Ok(FrameEffect::Continue(()))
                }
                SparseForwardEffect::Branch(_) if allow_jumps => {
                    Err(I::Error::from(InterpreterError::IndeterminateBranch))
                }
                SparseForwardEffect::Jump(_) | SparseForwardEffect::Branch(_) => Err(
                    I::Error::from(InterpreterError::CFGControlFlowInStructuredBody),
                ),
                SparseForwardEffect::Push { frame, results } => {
                    self.resume_slots = Some(results);
                    Ok(FrameEffect::Push {
                        parent: (),
                        child: frame,
                    })
                }
                SparseForwardEffect::Call(call) => {
                    let pending = CallRequest::pending(self.stage, self.index, call);
                    Ok(FrameEffect::Push {
                        parent: (),
                        child: pending.into(),
                    })
                }
                SparseForwardEffect::Yield(values) => {
                    Ok(FrameEffect::Complete(Completion::Yielded(values)))
                }
                SparseForwardEffect::Return(values) => {
                    Ok(FrameEffect::Complete(Completion::Returned(values)))
                }
            };
        }
        Err(I::Error::from(InterpreterError::BlockFellThrough(
            self.block,
        )))
    }

    /// Move to `target` (a CFG jump): bind its parameters and reset the
    /// cursor to its first statement.
    fn enter_block<I>(
        &mut self,
        interp: &mut I,
        target: Block,
        args: &Product<V>,
    ) -> Result<(), I::Error>
    where
        I: Env<Value = V, Anchor = SSAValue> + BlockQueries,
    {
        interp.bind_block_args(self.stage, self.index, target, args)?;
        self.cursor = interp.first_statement(self.stage, target)?;
        self.block = target;
        Ok(())
    }

    /// Write a completed child's values into the stashed result slots.
    pub(super) fn write_child_results<I>(
        &mut self,
        interp: &mut I,
        values: Product<V>,
    ) -> Result<(), I::Error>
    where
        I: Env<Value = V, Anchor = SSAValue>,
        I::Error: From<InterpreterError>,
    {
        let slots = self.resume_slots.take().ok_or_else(|| {
            I::Error::from(InterpreterError::Custom("body resume without result slots"))
        })?;
        interp.bind_values(self.index, slots.as_slice(), values)
    }
}
