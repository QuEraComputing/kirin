use kirin_interpreter::FrameStack;
use kirin_interpreter::engine::{Frame, FrameEffect, FrameEngine, InterpreterError, drive_frames};

struct Engine;

impl FrameEngine for Engine {
    type Error = InterpreterError;
}

#[derive(Debug, PartialEq)]
enum Step {
    Start,
    Nest(usize),
    Leaf,
    Fail,
}

type Effect = Result<FrameEffect<Step, usize>, InterpreterError>;

impl Frame<Engine> for Step {
    type Completion = usize;

    fn step_into(self, _: &mut Engine) -> Effect {
        match self {
            Self::Start => Ok(FrameEffect::Continue(Self::Nest(2))),
            Self::Nest(0) => Ok(FrameEffect::Push {
                parent: self,
                child: Self::Leaf,
            }),
            Self::Nest(n) => Ok(FrameEffect::Push {
                parent: self,
                child: Self::Nest(n - 1),
            }),
            Self::Leaf => Ok(FrameEffect::Done),
            Self::Fail => Err(InterpreterError::MissingStageName("test".into())),
        }
    }

    fn resume_done_into(self, _: &mut Engine) -> Effect {
        assert_eq!(self, Self::Nest(0));
        Ok(FrameEffect::Complete(0))
    }

    fn resume_into(self, value: usize, _: &mut Engine) -> Effect {
        assert_eq!(self, Self::Nest(value + 1));
        Ok(FrameEffect::Complete(value + 1))
    }
}

fn check_driver(stack: &mut impl FrameStack<Item = Step>) {
    for _ in 0..2 {
        stack.push_frame(Step::Start);
        assert_eq!(drive_frames(&mut Engine, stack), Ok(2));
        assert_eq!(stack.pop_frame(), None);
    }
    // A bare Done needs a pending parent.
    for root in [None, Some(Step::Leaf)] {
        if let Some(frame) = root {
            stack.push_frame(frame);
        }
        assert_eq!(
            drive_frames(&mut Engine, stack),
            Err(InterpreterError::EmptyFrameStack)
        );
    }
    stack.push_frame(Step::Start);
    stack.push_frame(Step::Fail);
    assert_eq!(
        drive_frames(&mut Engine, stack),
        Err(InterpreterError::MissingStageName("test".into()))
    );
    // The failed run's suspended parent is dropped, not left for the next run.
    assert_eq!(stack.pop_frame(), None);
    stack.push_frame(Step::Start);
    assert_eq!(drive_frames(&mut Engine, stack), Ok(2));
}

#[test]
fn vec_accepts_existing_type_arguments() {
    let run: fn(&mut Engine, &mut Vec<Step>) -> _ = drive_frames::<Engine, Step>;
    assert_eq!(run(&mut Engine, &mut vec![Step::Start]), Ok(2));
    check_driver(&mut Vec::new());
}

#[test]
fn boxed_and_borrowed_stacks_forward_to_the_inner_stack() {
    let mut boxed: Box<Vec<Step>> = Box::default();
    check_driver(&mut boxed);

    let mut inner = Vec::new();
    let mut borrowed = &mut inner;
    check_driver(&mut borrowed);

    let mut dynamic: Box<dyn FrameStack<Item = Step>> = Box::new(Vec::new());
    check_driver(&mut dynamic);
}

#[test]
fn custom_stack_requires_only_push_and_pop() {
    struct Stack(std::collections::VecDeque<Step>);

    impl FrameStack for Stack {
        type Item = Step;

        fn push_frame(&mut self, frame: Step) {
            self.0.push_front(frame);
        }

        fn pop_frame(&mut self) -> Option<Step> {
            self.0.pop_front()
        }
    }

    check_driver(&mut Stack(Default::default()));
}
