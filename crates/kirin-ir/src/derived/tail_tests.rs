//! Grow via individual edits so a list can have an indexed tail without
//! activation of the middle band. Publication alone cannot build this state.
use super::{OperandStage, operand_stage};
use crate::stage::positions::{PREFIX, PROMOTE};
use crate::{GetInfo, Id, Rewriter, SSAValue, Use, verify_derived};

fn deferred_list() -> (OperandStage, SSAValue, SSAValue) {
    let mut f = operand_stage();
    f.stage.set_use_positions(true);
    let x = f.x();
    let y: SSAValue = f.block.expect_info(&f.stage).arguments()[1].into();
    f.grow_to(160);
    let sites = x.expect_info(&f.stage).uses().to_vec();
    let mut rw = Rewriter::new(&mut f.stage);
    for &used in &sites[..128] {
        let Use::StatementOperand { stmt, index } = used else {
            unreachable!()
        };
        assert_eq!(rw.replace_operand(stmt, index, y).unwrap(), x);
        verify_derived(rw.stage()).unwrap();
    }
    let positions = &rw.stage().positions;
    assert!(!positions.cache().active(Id::from(y).raw()));
    let list = y.expect_info(rw.stage()).uses();
    assert_eq!(positions.cache().get(list[PROMOTE - 1]), None);
    assert_eq!(positions.cache().get(list[PROMOTE]), Some(PROMOTE));
    drop(rw);
    (f, x, y)
}

#[test]
fn tail_swaps_and_pops_leave_the_middle_band_deferred() {
    let (mut f, x, y) = deferred_list();
    let mut rw = Rewriter::new(&mut f.stage);
    while y.expect_info(rw.stage()).uses().len() > PROMOTE {
        let list = y.expect_info(rw.stage()).uses();
        let pos = if list.len().is_multiple_of(2) {
            list.len() - 1
        } else {
            PROMOTE
        };
        let Use::StatementOperand { stmt, index } = list[pos] else {
            unreachable!()
        };
        assert_eq!(rw.replace_operand(stmt, index, x).unwrap(), y);
        assert!(!rw.stage().positions.cache().active(Id::from(y).raw()));
        verify_derived(rw.stage()).unwrap();
    }
}

#[test]
fn a_middle_search_indexes_the_band_and_preserves_tail_hints() {
    let (mut f, x, y) = deferred_list();
    let Use::StatementOperand { stmt, index } = y.expect_info(&f.stage).uses()[PREFIX] else {
        unreachable!()
    };
    let mut rw = Rewriter::new(&mut f.stage);
    rw.replace_operand(stmt, index, x).unwrap();
    assert!(rw.stage().positions.cache().active(Id::from(y).raw()));
    verify_derived(rw.stage()).unwrap();
}

#[test]
fn deferred_tail_bulk_transfer_clears_old_hints() {
    let (mut f, x, y) = deferred_list();
    let mut rw = Rewriter::new(&mut f.stage);
    assert_eq!(rw.replace_all_uses(y, x).unwrap(), 129);
    verify_derived(rw.stage()).unwrap();
}

#[test]
fn a_stale_tail_hint_cannot_remove_the_wrong_use() {
    let (mut f, x, y) = deferred_list();
    let site = y.expect_info(&f.stage).uses()[PROMOTE + 1];
    let other = y.expect_info(&f.stage).uses()[PROMOTE];
    f.stage.positions.cache_mut().put(site, PROMOTE);
    assert!(verify_derived(&f.stage).is_err());
    let Use::StatementOperand { stmt, index } = site else {
        unreachable!()
    };
    let mut rw = Rewriter::new(&mut f.stage);
    rw.replace_operand(stmt, index, x).unwrap();
    assert!(y.expect_info(rw.stage()).uses().contains(&other));
    assert!(!y.expect_info(rw.stage()).uses().contains(&site));
    verify_derived(rw.stage()).unwrap();
}
