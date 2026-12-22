use super::*;

struct Engine;
impl FrameEngine for Engine {
    type Error = InterpreterError;
}

#[derive(Debug, PartialEq)]
enum TestFrame {
    Root,
    Chain(usize),
    Leaf,
    Fail,
}

impl Frame<Engine> for TestFrame {
    type Completion = usize;

    fn step_into(self, _: &mut Engine) -> Result<FrameEffect<Self, usize>, InterpreterError> {
        match self {
            Self::Root => Ok(FrameEffect::Continue(Self::Chain(32_767))),
            Self::Leaf => Ok(FrameEffect::Done),
            Self::Fail => Err(InterpreterError::Custom("step failed")),
            Self::Chain(depth) => Ok(FrameEffect::Push {
                parent: self,
                child: depth.checked_sub(1).map_or(Self::Leaf, Self::Chain),
            }),
        }
    }

    fn resume_done_into(
        self,
        _: &mut Engine,
    ) -> Result<FrameEffect<Self, usize>, InterpreterError> {
        assert_eq!(self, Self::Chain(0));
        Ok(FrameEffect::Complete(1))
    }

    fn resume_into(
        self,
        value: usize,
        _: &mut Engine,
    ) -> Result<FrameEffect<Self, usize>, InterpreterError> {
        assert_eq!(self, Self::Chain(value));
        Ok(FrameEffect::Complete(value + 1))
    }
}

#[test]
fn deep_chain_bubbles_both_kinds_of_completion_in_order() {
    let mut stack = vec![TestFrame::Root];
    assert_eq!(drive_frames(&mut Engine, &mut stack), Ok(32_768));
    assert!(stack.is_empty());
}

#[test]
fn a_root_must_produce_a_completion() {
    for mut stack in [vec![], vec![TestFrame::Leaf]] {
        assert_eq!(
            drive_frames(&mut Engine, &mut stack),
            Err(InterpreterError::EmptyFrameStack)
        );
    }
}

#[test]
fn first_error_leaves_suspended_parents_alone() {
    let mut stack = vec![TestFrame::Chain(0), TestFrame::Fail];
    assert_eq!(
        drive_frames(&mut Engine, &mut stack),
        Err(InterpreterError::Custom("step failed"))
    );
    assert_eq!(stack, [TestFrame::Chain(0)]);
}
