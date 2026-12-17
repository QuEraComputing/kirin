//! A one-slot branch can participate in CFG rewrites without exposing a Vec.
#![cfg(feature = "derive")]

mod common;

use common::TestType;
use kirin_ir::*;

#[derive(Debug, Clone, PartialEq, Dialect)]
#[kirin(type = TestType, crate = kirin_ir, terminator, branch_op)]
struct Jump {
    target: Successor,
    value: Option<SSAValue>,
}

impl BranchOp for Jump {
    fn successor_operands(&self, index: usize) -> Option<&[SSAValue]> {
        (index == 0).then_some(self.value.as_slice())
    }

    fn edit_successor_operands(
        &mut self,
        index: usize,
        edit: SuccessorOperandEdit,
    ) -> Result<(), SuccessorOperandEditError> {
        if index != 0 {
            return Err(SuccessorOperandEditError::NoOperands);
        }
        match edit {
            // The slot holds at most one value.
            SuccessorOperandEdit::Insert { .. } if self.value.is_some() => {
                Err(SuccessorOperandEditError::Unsupported)
            }
            SuccessorOperandEdit::Insert { at: 0, value } => {
                self.value = Some(value);
                Ok(())
            }
            SuccessorOperandEdit::Remove { at: 0 } if self.value.is_some() => {
                self.value = None;
                Ok(())
            }
            _ => Err(SuccessorOperandEditError::IndexOutOfRange),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Dialect)]
#[kirin(type = TestType, crate = kirin_ir)]
enum Lang {
    #[wraps]
    Branch(Jump),
    #[kirin(terminator)]
    Return,
}

#[test]
fn edit_inline_edge_or_reject_without_committing() {
    let mut stage = BuilderStageInfo::<Lang>::default();
    let ret = stage.statement().definition(Lang::Return).new();
    let target = stage.block().terminator(ret).new();
    let branch = stage
        .statement()
        .definition(Lang::Branch(Jump {
            target: Successor::from_block(target),
            value: None,
        }))
        .new();
    let entry = stage
        .block()
        .argument(TestType::I32)
        .terminator(branch)
        .new();
    stage.cfg().add_block(entry).add_block(target).new();
    let mut stage = stage.finalize().unwrap();
    let value: SSAValue = entry.expect_info(&stage).arguments()[0].into();
    let mut rw = Rewriter::new(&mut stage);
    let first = rw
        .insert_block_arg(target, 0, TestType::I32, |_, _| value)
        .unwrap();
    assert_eq!(
        branch.definition(rw.stage()).successor_operands(0),
        Some([value].as_slice())
    );
    assert_eq!(
        value.expect_info(rw.stage()).uses().as_slice(),
        &[Use::StatementOperand {
            stmt: branch,
            index: 0
        }]
    );
    verify_derived(rw.stage()).unwrap();
    let events = rw.events().len();
    // The full slot rejects the insertion: the list exists, the edit is refused.
    assert_eq!(
        rw.insert_block_arg(target, 1, TestType::I32, |_, _| value),
        Err(RewriteError::SuccessorOperandEditRejected {
            stmt: branch,
            successor: 0,
            edit: SuccessorOperandEdit::Insert { at: 1, value },
        })
    );
    assert_eq!(rw.events().len(), events);
    assert_eq!(target.expect_info(rw.stage()).arguments(), &[first]);
    assert_eq!(
        branch.definition(rw.stage()).successor_operands(0),
        Some([value].as_slice())
    );
    verify_derived(rw.stage()).unwrap();
    rw.erase_block_arg(target, 0).unwrap();
    assert!(first.get_info(rw.stage()).is_none());
    assert!(value.expect_info(rw.stage()).uses().is_empty());
    assert_eq!(
        branch.definition(rw.stage()).successor_operands(0),
        Some([].as_slice())
    );
    verify_derived(rw.stage()).unwrap();
}
