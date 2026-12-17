//! Default concrete frame-stack composition.
//!
//! Languages that need additional continuations define their own private
//! `FrameStackItem` enum instead of extending this closed default.

use crate::{Frame, FrameEffect, FrameEngine};

use super::{BlockFrame, CFGFrame, CallFrame, CallRequest, Completion, DiGraphFrame, RuleCall};

/// Private homogeneous stack element for the default concrete interpreter.
// `CFG` follows the IR's `CFG`/`CFGFrame` naming.
#[allow(clippy::upper_case_acronyms)]
pub(crate) enum FrameStackItem<V, E, K> {
    Rule(RuleCall<V, K>),
    Block(BlockFrame<V, E>),
    CFG(CFGFrame<V, E>),
    Call(CallFrame<V>),
    DiGraph(DiGraphFrame<V, E>),
}

impl<V, E, K> From<BlockFrame<V, E>> for FrameStackItem<V, E, K> {
    fn from(frame: BlockFrame<V, E>) -> Self {
        Self::Block(frame)
    }
}

impl<V, E, K> From<CFGFrame<V, E>> for FrameStackItem<V, E, K> {
    fn from(frame: CFGFrame<V, E>) -> Self {
        Self::CFG(frame)
    }
}

impl<V, E, K> From<CallRequest<V>> for FrameStackItem<V, E, K> {
    fn from(request: CallRequest<V>) -> Self {
        Self::Call(request.into())
    }
}

impl<V, E, K> From<DiGraphFrame<V, E>> for FrameStackItem<V, E, K> {
    fn from(frame: DiGraphFrame<V, E>) -> Self {
        Self::DiGraph(frame)
    }
}

impl<I, V, E, K> Frame<I> for FrameStackItem<V, E, K>
where
    I: FrameEngine,
    RuleCall<V, K>: Frame<I, FrameStackItem<V, E, K>, Completion = Completion<V>>,
    BlockFrame<V, E>: Frame<I, FrameStackItem<V, E, K>, Completion = Completion<V>>,
    CFGFrame<V, E>: Frame<I, FrameStackItem<V, E, K>, Completion = Completion<V>>,
    CallFrame<V>: Frame<I, FrameStackItem<V, E, K>, Completion = Completion<V>>,
    DiGraphFrame<V, E>: Frame<I, FrameStackItem<V, E, K>, Completion = Completion<V>>,
{
    type Completion = Completion<V>;

    #[inline(always)]
    fn step_into(self, interp: &mut I) -> Result<FrameEffect<Self, Self::Completion>, I::Error> {
        match self {
            Self::Rule(frame) => Ok(frame.step_into(interp)?.map_next(Self::Rule)),
            Self::Block(frame) => Ok(frame.step_into(interp)?.map_next(Self::Block)),
            Self::CFG(frame) => Ok(frame.step_into(interp)?.map_next(Self::CFG)),
            Self::Call(frame) => Ok(frame.step_into(interp)?.map_next(Self::Call)),
            Self::DiGraph(frame) => Ok(frame.step_into(interp)?.map_next(Self::DiGraph)),
        }
    }

    #[inline(always)]
    fn resume_done_into(
        self,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Self::Completion>, I::Error> {
        match self {
            Self::Rule(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::Rule)),
            Self::Block(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::Block)),
            Self::CFG(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::CFG)),
            Self::Call(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::Call)),
            Self::DiGraph(frame) => Ok(frame.resume_done_into(interp)?.map_next(Self::DiGraph)),
        }
    }

    #[inline(always)]
    fn resume_into(
        self,
        completion: Self::Completion,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Self::Completion>, I::Error> {
        match self {
            Self::Rule(frame) => Ok(frame.resume_into(completion, interp)?.map_next(Self::Rule)),
            Self::Block(frame) => Ok(frame.resume_into(completion, interp)?.map_next(Self::Block)),
            Self::CFG(frame) => Ok(frame.resume_into(completion, interp)?.map_next(Self::CFG)),
            Self::Call(frame) => Ok(frame.resume_into(completion, interp)?.map_next(Self::Call)),
            Self::DiGraph(frame) => Ok(frame
                .resume_into(completion, interp)?
                .map_next(Self::DiGraph)),
        }
    }
}
