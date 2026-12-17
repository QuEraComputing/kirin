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
    Rule(Box<RuleCall<V, K>>),
    Block(Box<BlockFrame<V, E>>),
    CFG(Box<CFGFrame<V, E>>),
    Call(Box<CallFrame<V>>),
    DiGraph(Box<DiGraphFrame<V, E>>),
}

impl<V, E, K> FrameStackItem<V, E, K> {
    pub(crate) fn rule(frame: RuleCall<V, K>) -> Self {
        Self::Rule(Box::new(frame))
    }
}

// The frame protocol consumes the active member. Refill its box only when
// the member survives the transition. A completed or failed frame drops the
// empty allocation, and a suspended parent keeps it throughout the call.
#[inline(always)]
fn advance<P, F, C, E>(
    mut slot: Box<P>,
    wrap: impl FnOnce(Box<P>) -> F,
    run: impl FnOnce(P) -> Result<FrameEffect<P, C, F>, E>,
) -> Result<FrameEffect<F, C>, E> {
    Ok(match run(*slot)? {
        FrameEffect::Continue(next) => {
            *slot = next;
            FrameEffect::Continue(wrap(slot))
        }
        FrameEffect::Push { parent, child } => {
            *slot = parent;
            FrameEffect::Push {
                parent: wrap(slot),
                child,
            }
        }
        FrameEffect::Done => FrameEffect::Done,
        FrameEffect::Complete(value) => FrameEffect::Complete(value),
    })
}

impl<V, E, K> From<BlockFrame<V, E>> for FrameStackItem<V, E, K> {
    fn from(frame: BlockFrame<V, E>) -> Self {
        Self::Block(Box::new(frame))
    }
}

impl<V, E, K> From<CFGFrame<V, E>> for FrameStackItem<V, E, K> {
    fn from(frame: CFGFrame<V, E>) -> Self {
        Self::CFG(Box::new(frame))
    }
}

impl<V, E, K> From<CallRequest<V>> for FrameStackItem<V, E, K> {
    fn from(request: CallRequest<V>) -> Self {
        Self::Call(Box::new(request.into()))
    }
}

impl<V, E, K> From<DiGraphFrame<V, E>> for FrameStackItem<V, E, K> {
    fn from(frame: DiGraphFrame<V, E>) -> Self {
        Self::DiGraph(Box::new(frame))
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
            Self::Rule(slot) => advance(slot, Self::Rule, |frame| frame.step_into(interp)),
            Self::Block(slot) => advance(slot, Self::Block, |frame| frame.step_into(interp)),
            Self::CFG(slot) => advance(slot, Self::CFG, |frame| frame.step_into(interp)),
            Self::Call(slot) => advance(slot, Self::Call, |frame| frame.step_into(interp)),
            Self::DiGraph(slot) => advance(slot, Self::DiGraph, |frame| frame.step_into(interp)),
        }
    }

    #[inline(always)]
    fn resume_done_into(
        self,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Self::Completion>, I::Error> {
        match self {
            Self::Rule(slot) => advance(slot, Self::Rule, |frame| frame.resume_done_into(interp)),
            Self::Block(slot) => advance(slot, Self::Block, |frame| frame.resume_done_into(interp)),
            Self::CFG(slot) => advance(slot, Self::CFG, |frame| frame.resume_done_into(interp)),
            Self::Call(slot) => advance(slot, Self::Call, |frame| frame.resume_done_into(interp)),
            Self::DiGraph(slot) => {
                advance(slot, Self::DiGraph, |frame| frame.resume_done_into(interp))
            }
        }
    }

    #[inline(always)]
    fn resume_into(
        self,
        completion: Self::Completion,
        interp: &mut I,
    ) -> Result<FrameEffect<Self, Self::Completion>, I::Error> {
        match self {
            Self::Rule(slot) => advance(slot, Self::Rule, |frame| {
                frame.resume_into(completion, interp)
            }),
            Self::Block(slot) => advance(slot, Self::Block, |frame| {
                frame.resume_into(completion, interp)
            }),
            Self::CFG(slot) => advance(slot, Self::CFG, |frame| {
                frame.resume_into(completion, interp)
            }),
            Self::Call(slot) => advance(slot, Self::Call, |frame| {
                frame.resume_into(completion, interp)
            }),
            Self::DiGraph(slot) => advance(slot, Self::DiGraph, |frame| {
                frame.resume_into(completion, interp)
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::FrameStackItem;

    #[test]
    fn stack_slot_size_is_independent_of_value_and_continuation_size() {
        type Small = FrameStackItem<u8, (), ()>;
        type Large = FrameStackItem<[u64; 16], (), [u64; 32]>;
        assert_eq!(size_of::<Large>(), size_of::<Small>());
        assert!(size_of::<Large>() <= 2 * size_of::<usize>());
    }
}
