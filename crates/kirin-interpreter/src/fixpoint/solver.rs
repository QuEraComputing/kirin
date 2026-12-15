//! The worklist loop.
//!
//! [`drain_worklist`](StandardFixpointInterpreter::drain_worklist) pops work
//! items and analyses each one: its entry frame runs to completion (via
//! [`run_frame`](StandardFixpointInterpreter::run_frame), see `runner.rs`), and
//! the [`WorkAnalysis`] handles the completion, scheduling whatever must rerun.
//! This nests *outside* the frame loop: the frame stack is the transfer, this
//! worklist is the fixpoint.

use crate::{Frame, Interp};

use super::{FixpointProfile, StandardFixpointInterpreter, WorkAnalysis};

impl<I, P, Store> StandardFixpointInterpreter<I, P, Store>
where
    I: Interp,
    P: FixpointProfile<I>,
{
    /// Schedule several work items and analyse them (and everything they
    /// schedule) to a fixpoint.
    ///
    /// A dataflow equation system with no single entry — e.g. backward liveness,
    /// where every block must be visited even if unreachable from one seed —
    /// schedules every work item up front rather than relying on dependencies to
    /// reach them.
    pub fn solve_many<Analysis>(
        &mut self,
        analysis: &mut Analysis,
        entries: impl IntoIterator<Item = P::Work>,
    ) -> Result<(), I::Error>
    where
        P::Frame: Frame<Self, Completion = P::Completion>,
        Analysis: WorkAnalysis<Self, P::Work, P::Frame, P::Completion, I::Error>,
    {
        for entry in entries {
            self.schedule(entry);
        }
        self.drain_worklist(analysis)
    }

    /// Pop and analyse work items until the worklist is empty.
    pub fn drain_worklist<Analysis>(&mut self, analysis: &mut Analysis) -> Result<(), I::Error>
    where
        P::Frame: Frame<Self, Completion = P::Completion>,
        Analysis: WorkAnalysis<Self, P::Work, P::Frame, P::Completion, I::Error>,
    {
        while let Some(work) = self.next_work() {
            self.analyze_work(analysis, work)?;
        }

        Ok(())
    }

    fn analyze_work<Analysis>(
        &mut self,
        analysis: &mut Analysis,
        work: P::Work,
    ) -> Result<(), I::Error>
    where
        P::Frame: Frame<Self, Completion = P::Completion>,
        Analysis: WorkAnalysis<Self, P::Work, P::Frame, P::Completion, I::Error>,
    {
        self.current_work = Some(work.clone());
        let root = match analysis.entry_frame(self, &work) {
            Ok(root) => root,
            Err(error) => {
                self.current_work = None;
                return Err(error);
            }
        };
        let completion = match self.run_frame(root) {
            Ok(completion) => completion,
            Err(error) => {
                self.current_work = None;
                return Err(error);
            }
        };
        self.current_work = None;
        analysis.complete_work(self, work, completion)
    }
}

#[cfg(test)]
mod tests {
    use kirin_ir::{CompileStage, Statement};

    use crate::{EnvIndex, ForwardEval, FrameEffect, InterpreterError};

    use super::*;

    struct TestInterp;

    impl Interp for TestInterp {
        type Value = ();
        type Error = InterpreterError;
        type Effect = ();
        type Semantics = ForwardEval;

        fn stage(&self) -> CompileStage {
            unreachable!("the test does not interpret statements")
        }

        fn statement(&self) -> Statement {
            unreachable!("the test does not interpret statements")
        }

        fn index(&self) -> EnvIndex {
            unreachable!("the test does not interpret statements")
        }
    }

    struct VisitProfile;

    impl FixpointProfile<TestInterp> for VisitProfile {
        type Work = char;
        type Frame = VisitFrame;
        type Completion = ();
    }

    type Driver = StandardFixpointInterpreter<TestInterp, VisitProfile, Vec<char>>;

    struct VisitFrame(char);

    impl Frame<Driver> for VisitFrame {
        type Completion = ();

        fn step_into(self, driver: &mut Driver) -> Result<FrameEffect<Self, ()>, InterpreterError> {
            assert_eq!(driver.current_work(), Some(&self.0));
            if driver.store().is_empty() {
                driver.schedule(self.0);
                driver.schedule(self.0);
            }
            driver.store_mut().push(self.0);
            Ok(FrameEffect::Complete(()))
        }

        fn resume_done_into(
            self,
            _: &mut Driver,
        ) -> Result<FrameEffect<Self, ()>, InterpreterError> {
            unreachable!("visit frames have no children")
        }

        fn resume_into(
            self,
            _: (),
            _: &mut Driver,
        ) -> Result<FrameEffect<Self, ()>, InterpreterError> {
            unreachable!("visit frames have no children")
        }
    }

    struct RecordVisits;

    impl WorkAnalysis<Driver, char, VisitFrame, (), InterpreterError> for RecordVisits {
        fn entry_frame(
            &mut self,
            _: &mut Driver,
            work: &char,
        ) -> Result<VisitFrame, InterpreterError> {
            Ok(VisitFrame(*work))
        }

        fn complete_work(
            &mut self,
            _: &mut Driver,
            _: char,
            _: (),
        ) -> Result<(), InterpreterError> {
            Ok(())
        }
    }

    #[test]
    fn duplicate_requests_preserve_fifo_and_dequeued_work_can_run_again() {
        let mut driver = Driver::new(TestInterp, Vec::new());
        let mut analysis = RecordVisits;
        driver
            .solve_many(&mut analysis, ['a', 'b', 'a', 'c', 'b'])
            .unwrap();
        assert_eq!(driver.store(), &['a', 'b', 'c', 'a']);

        driver.solve_many(&mut analysis, ['b', 'b']).unwrap();
        assert_eq!(driver.store(), &['a', 'b', 'c', 'a', 'b']);
    }
}
