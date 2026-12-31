//! Stress the optional reverse-list mirrors through publication and rewriting.
use super::{OperandStage, operand, operand_stage};
use crate::testing::dialect::TestLang;
use crate::{GetInfo, Mismatch, SSAValue, Use, VerifyError, verify_derived};

#[test]
fn stale_position_cannot_redirect_removal_to_another_operand() {
    let mut f = operand_stage();
    f.stage.set_use_positions(true);
    let x = f.x();
    let y: SSAValue = f.block.expect_info(&f.stage).arguments()[1].into();
    f.grow_to(65);
    let Use::StatementOperand { stmt, index } = x.expect_info(&f.stage).uses()[35] else {
        unreachable!()
    };
    let site = operand(stmt, index);
    f.stage.positions.cache_mut().put(site, 1);
    let Err(VerifyError::Mismatch(errors)) = verify_derived(&f.stage) else {
        panic!("expected a stale position");
    };
    assert!(matches!(
        errors.as_slice(),
        [Mismatch::PositionCache { site: Some(stale), .. }] if *stale == site
    ));
    let mut rw = crate::Rewriter::new(&mut f.stage);
    assert_eq!(rw.replace_operand(stmt, index, y).unwrap(), x);
    assert_eq!(x.expect_info(rw.stage()).uses().len(), 64);
    assert!(
        x.expect_info(rw.stage())
            .uses()
            .contains(&operand(f.consumer, 0))
    );
    assert!(!x.expect_info(rw.stage()).uses().contains(&site));
    verify_derived(rw.stage()).unwrap();
}

impl OperandStage {
    pub(super) fn grow_to(&mut self, count: usize) {
        let x = self.x();
        let n = x.expect_info(&self.stage).uses().len();
        self.stage
            .with_builder(|b| {
                for _ in n..count {
                    let stmt = b.statement().definition(TestLang::Use(x)).new();
                    b.block().stmt(stmt).new();
                }
            })
            .unwrap();
    }
}

#[test]
fn adaptive_tail_survives_crossings_swaps_and_bulk_rewrites() {
    use crate::stage::positions::{PREFIX, PROMOTE};
    let mut f = operand_stage();
    f.stage.set_use_positions(true);
    let x = f.x();
    let y: SSAValue = f.block.expect_info(&f.stage).arguments()[1].into();
    let raw = crate::Id::from(x).raw();
    f.grow_to(PROMOTE - 1);
    assert!(!f.stage.positions.cache().active(raw));
    verify_derived(&f.stage).unwrap();
    assert_eq!(f.stage.positions.cache().pair_capacity(), 0);
    f.grow_to(PROMOTE);
    assert!(f.stage.positions.cache().active(raw));
    let tail = x.expect_info(&f.stage).uses()[PROMOTE - 1];
    assert_eq!(
        f.stage
            .positions
            .cache()
            .get(x.expect_info(&f.stage).uses()[PREFIX]),
        Some(PREFIX)
    );
    verify_derived(&f.stage).unwrap();
    {
        let mut rw = crate::Rewriter::new(&mut f.stage);
        // Move the indexed tail into the unindexed prefix, then repeatedly
        // grow and shrink the same list by a single slot.
        for _ in 0..4 {
            rw.replace_operand(f.add, 0, y).unwrap();
            assert!(rw.stage().positions.cache().active(raw));
            assert_eq!(rw.stage().positions.cache().get(tail), None);
            verify_derived(rw.stage()).unwrap();
            rw.replace_operand(f.add, 0, x).unwrap();
            assert_eq!(
                rw.stage().positions.cache().get(operand(f.add, 0)),
                Some(PROMOTE - 1)
            );
            verify_derived(rw.stage()).unwrap();
        }
    }
    // Drive a cloned list to the low watermark, then back through the
    // band. No old hints may leak into the next activation.
    let mut copy = f.stage.clone();
    let mut rw = crate::Rewriter::new(&mut copy);
    let mut sites = Vec::new();
    for len in (PREFIX..PROMOTE).rev() {
        let Use::StatementOperand { stmt, index } = x.expect_info(rw.stage()).uses()[0] else {
            unreachable!()
        };
        sites.push((stmt, index));
        rw.replace_operand(stmt, index, y).unwrap();
        assert_eq!(rw.stage().positions.cache().active(raw), len > PREFIX);
        verify_derived(rw.stage()).unwrap();
    }
    for (stmt, index) in sites {
        rw.replace_operand(stmt, index, x).unwrap();
        assert!(!rw.stage().positions.cache().active(raw));
        verify_derived(rw.stage()).unwrap();
    }
    // Undoing just the last append needs no index. A subsequent search
    // at the same length promotes once, even when the list shrinks again.
    let Use::StatementOperand { stmt, index } = x.expect_info(rw.stage()).uses()[PROMOTE - 1]
    else {
        unreachable!()
    };
    rw.replace_operand(stmt, index, y).unwrap();
    rw.replace_operand(stmt, index, x).unwrap();
    assert!(!rw.stage().positions.cache().active(raw));
    let Use::StatementOperand { stmt, index } = x.expect_info(rw.stage()).uses()[PREFIX] else {
        unreachable!()
    };
    rw.replace_operand(stmt, index, y).unwrap();
    assert!(rw.stage().positions.cache().active(raw));
    verify_derived(rw.stage()).unwrap();
    f.grow_to(600);
    let mut cloned = f.stage.clone();
    let mut rw = crate::Rewriter::new(&mut cloned);
    let mut toggle = false;
    assert_eq!(
        rw.replace_uses_if(x, y, |_, _| {
            toggle = !toggle;
            toggle
        })
        .unwrap(),
        300
    );
    verify_derived(rw.stage()).unwrap();
    assert_eq!(rw.replace_all_uses(y, x).unwrap(), 301);
    verify_derived(rw.stage()).unwrap();
    assert_eq!(x.expect_info(&f.stage).uses().len(), 600);
    verify_derived(&f.stage).unwrap();
}

#[test]
fn filtered_transfer_keeps_offsets_before_the_first_moved_use() {
    use crate::stage::positions::PREFIX;
    let mut f = operand_stage();
    f.stage.set_use_positions(true);
    let x = f.x();
    let y: SSAValue = f.block.expect_info(&f.stage).arguments()[1].into();
    f.grow_to(600);
    let list = x.expect_info(&f.stage).uses().to_vec();
    let (kept, moved) = (list[PREFIX], list[500]);
    let mut rw = crate::Rewriter::new(&mut f.stage);
    assert_eq!(
        rw.replace_uses_if(x, y, |_, site| site == moved).unwrap(),
        1
    );
    assert_eq!(rw.stage().positions.cache().get(kept), Some(PREFIX));
    assert_eq!(rw.stage().positions.cache().get(moved), None);
    assert_eq!(x.expect_info(rw.stage()).uses()[500], list[501]);
    verify_derived(rw.stage()).unwrap();
    // Turning the cache off and on again rebuilds the same index.
    let mut copy = rw.stage().clone();
    copy.set_use_positions(false);
    assert!(!copy.use_positions());
    copy.set_use_positions(true);
    verify_derived(&copy).unwrap();
}

#[test]
fn erasing_a_body_forgets_offsets_of_readers_of_its_deleted_results() {
    use crate::stage::positions::PROMOTE;
    use crate::testing::dialect::TestType;
    use crate::{InsertionPoint, Rewriter};
    let mut f = operand_stage();
    f.stage.set_use_positions(true);
    let mut rw = Rewriter::new(&mut f.stage);
    let body = rw.new_block([]);
    let result = rw.new_result(TestType::I32);
    rw.create(
        InsertionPoint::BeforeTerminator(body),
        TestLang::Def(result),
    )
    .unwrap();
    let r = SSAValue::from(result);
    // `r` is defined before its readers, so it is deleted before they are.
    for _ in 0..PROMOTE {
        rw.create(InsertionPoint::BeforeTerminator(body), TestLang::Add(r, r))
            .unwrap();
    }
    let sites = r.expect_info(rw.stage()).uses().to_vec();
    assert!(
        sites
            .iter()
            .any(|&site| rw.stage().positions.cache().get(site).is_some())
    );
    rw.erase_body(body).unwrap();
    for site in sites {
        assert_eq!(rw.stage().positions.cache().get(site), None);
    }
    assert_eq!(rw.stage().positions.cache().other_len(), 0);
    verify_derived(rw.stage()).unwrap();
}
