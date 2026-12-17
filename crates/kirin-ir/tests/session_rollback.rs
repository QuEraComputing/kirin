//! A `StageInfo::with_builder` session is all-or-nothing: when it fails, the
//! stage is exactly as it was before the session, and the next session still
//! derives only what it adds.

mod common;

use common::*;
use kirin_ir::*;

/// Every arena's length (tombstones included) and every live item, printed.
/// Equal snapshots mean equal IR, equal metadata and equal next ids.
fn snapshot(stage: &StageInfo<BuilderDialect>) -> Vec<String> {
    let mut out = vec![format!(
        "lengths {:?}",
        [
            stage.ssa_arena().len(),
            stage.statement_arena().len(),
            stage.block_arena().len(),
            stage.cfg_arena().len(),
            stage.digraph_arena().len(),
            stage.ungraph_arena().len(),
            stage.staged_function_arena().len(),
            stage.module_arena().len(),
        ]
    )];
    out.extend(stage.ssa_arena().iter().map(|i| format!("{:?}", **i)));
    out.extend(stage.statement_arena().iter().map(|i| format!("{:?}", **i)));
    out.extend(stage.block_arena().iter().map(|i| format!("{:?}", **i)));
    out.extend(stage.cfg_arena().iter().map(|i| format!("{:?}", **i)));
    out.extend(stage.digraph_arena().iter().map(|i| format!("{:?}", **i)));
    out.extend(stage.ungraph_arena().iter().map(|i| format!("{:?}", **i)));
    out.extend(
        stage
            .staged_function_arena()
            .iter()
            .map(|i| format!("{:?}", **i)),
    );
    out.extend(stage.module_arena().iter().map(|i| format!("{:?}", **i)));
    out
}

/// The stage equals `before`, its mirrors match a full derivation, and a
/// later session builds on it.
fn assert_unchanged(stage: &mut StageInfo<BuilderDialect>, before: &[String]) {
    assert_eq!(snapshot(stage), before);
    verify_derived(stage).expect("mirrors match the IR");
    let full = BuilderStageInfo::from(stage.clone())
        .finalize()
        .expect("the stage is valid IR");
    assert_eq!(snapshot(&full), before);
    stage
        .with_builder(|b| {
            let ret = b.statement().definition(BuilderDialect::Return).new();
            b.block().terminator(ret).new();
        })
        .expect("a later session succeeds");
    verify_derived(stage).expect("mirrors match the IR");
}

/// `entry(x: i32) { use x; return }` and an empty block.
fn stage_with_x() -> (StageInfo<BuilderDialect>, SSAValue, Block) {
    let mut stage = new_stage();
    let x = stage.block_argument().index(0);
    let reader = stage.statement().definition(BuilderDialect::Use(x)).new();
    let ret = stage.statement().definition(BuilderDialect::Return).new();
    let entry = stage
        .block()
        .argument(TestType::I32)
        .stmt(reader)
        .terminator(ret)
        .new();
    let empty = stage.block().new();
    let stage = stage.finalize().expect("valid IR");
    let x = SSAValue::from(entry.expect_info(&stage).arguments()[0]);
    (stage, x, empty)
}

#[test]
fn a_failed_session_removes_what_it_created() {
    let (mut stage, x, _) = stage_with_x();
    let before = snapshot(&stage);
    let err = stage
        .with_builder(|b| {
            let reader = b.statement().definition(BuilderDialect::Use(x)).new();
            let ret = b.statement().definition(BuilderDialect::Return).new();
            b.block().stmt(reader).terminator(ret).new();
            let placeholder = b.block_argument().index(0);
            b.statement()
                .definition(BuilderDialect::Use(placeholder))
                .new();
        })
        .expect_err("the placeholder is never resolved");
    assert!(matches!(err, FinalizeError::UnresolvedSSA(_)), "{err}");
    assert_eq!(x.expect_info(&stage).uses().len(), 1);
    assert_unchanged(&mut stage, &before);
}

#[test]
fn a_failed_session_undoes_its_writes_to_older_items() {
    let (mut stage, x, empty) = stage_with_x();
    let before = snapshot(&stage);
    stage
        .with_builder(|b| {
            b.ssa_mut(x).expect("x is live").set_ty(TestType::I64);
            let reader = b.statement().definition(BuilderDialect::Use(x)).new();
            b.attach_statements_to_block(empty, &[reader], None);
            let placeholder = b.block_argument().index(0);
            b.statement()
                .definition(BuilderDialect::Use(placeholder))
                .new();
        })
        .expect_err("the placeholder is never resolved");
    assert_eq!(x.expect_info(&stage).ty(), &TestType::I32);
    assert_eq!(empty.expect_info(&stage).statements().len(), 0);
    assert_unchanged(&mut stage, &before);
}

#[test]
fn a_session_with_a_dangling_reference_is_undone() {
    let (mut stage, x, empty) = stage_with_x();
    let before = snapshot(&stage);
    stage
        .with_builder(|b| {
            let future = b.next_ssa_id();
            let reader = b.statement().definition(BuilderDialect::Use(future)).new();
            let user = b.statement().definition(BuilderDialect::Use(x)).new();
            b.attach_statements_to_block(empty, &[user, reader], None);
        })
        .expect_err("the operand names a value that does not exist");
    assert_unchanged(&mut stage, &before);
}

#[test]
fn try_with_builder_undoes_a_session_whose_closure_fails() {
    let (mut stage, x, empty) = stage_with_x();
    let before = snapshot(&stage);
    let err = stage
        .try_with_builder(|b| {
            b.ssa_mut(x).expect("x is live").set_ty(TestType::I64);
            let reader = b.statement().definition(BuilderDialect::Use(x)).new();
            let ret = b.statement().definition(BuilderDialect::Return).new();
            b.block().stmt(reader).terminator(ret).new();
            let other = b.statement().definition(BuilderDialect::Use(x)).new();
            b.attach_statements_to_block(empty, &[other], None);
            Err::<(), _>(FinalizeError::TestSSA(x))
        })
        .expect_err("the closure fails");
    assert_eq!(err, FinalizeError::TestSSA(x));
    assert_unchanged(&mut stage, &before);
}

#[test]
fn a_panicking_session_is_undone() {
    let (mut stage, x, empty) = stage_with_x();
    let before = snapshot(&stage);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        stage.with_builder(|b| {
            let reader = b.statement().definition(BuilderDialect::Use(x)).new();
            b.attach_statements_to_block(empty, &[reader], None);
            panic!("construction failed halfway");
        })
    }));
    let payload = caught.expect_err("the panic must not be swallowed");
    assert_eq!(
        payload.downcast_ref::<&'static str>(),
        Some(&"construction failed halfway")
    );
    assert_unchanged(&mut stage, &before);
}

/// Sessions on a stage of `n` blocks, before and after a failed one, take
/// about the same time: the failure leaves the stage sealed.
#[test]
fn sessions_after_a_failed_one_cost_what_they_add() {
    const N: usize = 20_000;
    const SESSIONS: usize = 200;
    let mut stage = new_stage();
    let blocks: Vec<Block> = (0..N)
        .map(|_| {
            let ret = stage.statement().definition(BuilderDialect::Return).new();
            stage.block().argument(TestType::I32).terminator(ret).new()
        })
        .collect();
    let mut stage = stage.finalize().expect("valid IR");
    let x = SSAValue::from(blocks[0].expect_info(&stage).arguments()[0]);
    let run = |stage: &mut StageInfo<BuilderDialect>| {
        let start = std::time::Instant::now();
        for _ in 0..SESSIONS {
            stage
                .with_builder(|b| {
                    let reader = b.statement().definition(BuilderDialect::Use(x)).new();
                    let ret = b.statement().definition(BuilderDialect::Return).new();
                    b.block().stmt(reader).terminator(ret).new();
                })
                .expect("the session builds valid IR");
        }
        start.elapsed()
    };
    let before = run(&mut stage);
    stage
        .with_builder(|b| {
            b.ssa_mut(x).expect("x is live").set_ty(TestType::I64);
            let placeholder = b.block_argument().index(0);
            b.statement()
                .definition(BuilderDialect::Use(placeholder))
                .new();
        })
        .expect_err("the placeholder is never resolved");
    let after = run(&mut stage);
    // A full derivation of the stage costs far more than a session, so a
    // stage left unsealed takes orders of magnitude longer.
    assert!(
        after < before * 20 + std::time::Duration::from_millis(50),
        "before {before:?}, after {after:?}"
    );
    verify_derived(&stage).expect("mirrors match the IR");
}

#[test]
fn a_failed_session_forgets_its_modules_and_symbols() {
    let (mut stage, x, _) = stage_with_x();
    let before = snapshot(&stage);
    stage
        .with_builder(|b| {
            let name = b.symbol_table_mut().intern("m".to_string());
            b.module().name(name).new();
            b.set_name(None);
            b.block_argument().index(0);
        })
        .expect_err("the placeholder is never resolved");
    assert_eq!(snapshot(&stage), before);
    assert_eq!(stage.symbol_table().lookup("m"), None);
    stage
        .with_builder(|b| {
            let name = b.symbol_table_mut().intern("m".to_string());
            let reader = b.statement().definition(BuilderDialect::Use(x)).new();
            b.block().stmt(reader).new();
            b.module().name(name).new()
        })
        .expect("the name is free again");
    let name = stage.symbol_table().lookup("m").expect("interned");
    assert!(stage.module_by_name(name).is_some());
}

/// A savepoint is open only in the session that took it: one returned out
/// of a finished session is rejected by the next session rather than
/// undoing that session's own savepoint at the same depth.
#[test]
#[should_panic(expected = "is not open")]
fn a_savepoint_from_a_finished_session_is_rejected() {
    let (mut stage, _, _) = stage_with_x();
    let stale = stage
        .with_builder(|b| b.savepoint())
        .expect("an empty session succeeds");
    let _ = stage.with_builder(|b| {
        let own = b.savepoint();
        b.statement().definition(BuilderDialect::Nop).new();
        b.rollback_to(stale);
        b.release(own);
    });
}

/// A savepoint closed by rolling back an earlier one is rejected, even when
/// a later savepoint is open at the same depth.
#[test]
#[should_panic(expected = "is not open")]
fn a_closed_savepoint_is_rejected_at_a_reused_depth() {
    let (mut stage, _, _) = stage_with_x();
    let _ = stage.with_builder(|b| {
        let outer = b.savepoint();
        let closed = b.savepoint();
        b.rollback_to(outer);
        let reopened = b.savepoint();
        let own = b.savepoint();
        b.statement().definition(BuilderDialect::Nop).new();
        b.rollback_to(closed);
        b.release(own);
        b.release(reopened);
    });
}

/// A failed session that attached older detached statements to a module
/// detaches them again.
#[test]
fn a_failed_session_detaches_older_statements_from_its_module() {
    let (mut stage, x, _) = stage_with_x();
    let members = stage
        .with_builder(|b| {
            let first = b.statement().definition(BuilderDialect::Use(x)).new();
            let second = b.statement().definition(BuilderDialect::Use(x)).new();
            vec![first, second]
        })
        .expect("the session builds valid IR");
    let before = snapshot(&stage);
    stage
        .with_builder(|b| {
            b.module().members(members).new();
            b.block_argument().index(0);
        })
        .expect_err("the placeholder is never resolved");
    assert_unchanged(&mut stage, &before);
}

/// A savepoint taken on an unrelated builder is rejected, even when it has
/// the same depth as the session's own frame, so it cannot close that frame
/// and let the rest of the session escape the rollback.
#[test]
#[should_panic(expected = "is not open")]
fn a_savepoint_from_an_unrelated_builder_is_rejected() {
    let (mut stage, _, _) = stage_with_x();
    let mut other = BuilderStageInfo::<BuilderDialect>::default();
    let foreign = other.savepoint();
    let _ = stage.with_builder(|b| {
        b.rollback_to(foreign);
    });
}

/// A savepoint taken on a builder made from a clone of the stage is rejected
/// by the stage's own session.
#[test]
#[should_panic(expected = "is not open")]
fn a_savepoint_from_a_cloned_stage_is_rejected() {
    let (mut stage, _, _) = stage_with_x();
    let mut other = BuilderStageInfo::from(stage.clone());
    let foreign = other.savepoint();
    let _ = stage.with_builder(|b| {
        b.rollback_to(foreign);
    });
}

/// Rejecting a foreign savepoint leaves the session undone: the panic rolls
/// it back, and the next session takes the incremental path.
#[test]
fn a_session_given_a_foreign_savepoint_is_still_undone() {
    let (mut stage, x, empty) = stage_with_x();
    let before = snapshot(&stage);
    let mut other = BuilderStageInfo::<BuilderDialect>::default();
    let foreign = other.savepoint();
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = stage.with_builder(|b| {
            b.rollback_to(foreign);
            let r = b.statement().definition(BuilderDialect::Use(x)).new();
            b.attach_statements_to_block(empty, &[r], None);
            b.ssa_mut(x).unwrap().set_ty(TestType::I64);
            let p = b.block_argument().index(0);
            b.statement().definition(BuilderDialect::Use(p)).new();
        });
    }));
    assert!(unwound.is_err(), "the foreign savepoint is rejected");
    assert_unchanged(&mut stage, &before);
}

// The frames that undo a session live inside the builder, so a session that
// replaces its builder cannot be rolled back. Ending the session detects it.

#[test]
#[should_panic(expected = "the builder lent to this session was replaced")]
fn a_session_that_takes_its_builder_panics() {
    let (mut stage, x, _) = stage_with_x();
    let _ = stage.with_builder(|b| {
        b.statement().definition(BuilderDialect::Use(x)).new();
        drop(std::mem::take(b));
    });
}

#[test]
fn a_session_that_assigns_over_its_builder_and_panics_resumes_its_own_panic() {
    let (mut stage, _, _) = stage_with_x();
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = stage.with_builder(|b| {
            *b = BuilderStageInfo::default();
            panic!("construction failed halfway");
        });
    }));
    let payload = caught.expect_err("the panic must not be swallowed");
    assert_eq!(
        payload.downcast_ref::<&'static str>(),
        Some(&"construction failed halfway"),
        "the original panic resumes, not a second one"
    );
    // The original IR left with the replaced builder: the stage is empty.
    assert_eq!(snapshot(&stage), snapshot(&StageInfo::default()));
}

#[test]
#[should_panic(expected = "the builder lent to this session was replaced")]
fn a_failing_session_that_assigns_over_its_builder_panics() {
    let (mut stage, _, _) = stage_with_x();
    let _: Result<(), FinalizeError> = stage.try_with_builder(|b| {
        *b = BuilderStageInfo::default();
        Err(FinalizeError::MalformedIR(Vec::new()))
    });
}

#[test]
#[should_panic(expected = "the builder lent to this session was replaced")]
fn swapping_the_builders_of_two_nested_sessions_panics() {
    let (mut first, _, _) = stage_with_x();
    let (mut second, _, _) = stage_with_x();
    let _ = first.with_builder(|a| {
        let _ = second.with_builder(|b| std::mem::swap(a, b));
    });
}

#[test]
#[should_panic(expected = "the builder lent to this session was replaced")]
fn swapping_in_a_builder_made_outside_the_session_panics() {
    let (mut stage, _, _) = stage_with_x();
    let mut outside = BuilderStageInfo::from(stage.clone());
    let _ = stage.with_builder(|b| std::mem::swap(b, &mut outside));
}

/// A builder made from a clone of another's arenas is another builder: a
/// savepoint taken on the original is not open on it.
#[test]
#[should_panic(expected = "is not open")]
fn a_savepoint_is_rejected_by_a_builder_cloned_from_its_arenas() {
    let (stage, x, _) = stage_with_x();
    let mut builder = BuilderStageInfo::from(stage);
    let savepoint = builder.savepoint();
    builder.statement().definition(BuilderDialect::Use(x)).new();
    let mut copy = StageInfo::default();
    *copy = (*builder).clone();
    let mut clone = BuilderStageInfo::from(copy);
    clone.rollback_to(savepoint);
}

/// A copy of a builder's arenas is the builder's current state, without its
/// open frames: a failing session on a stage holding the copy undoes only
/// itself, not what the source did after its savepoint.
#[test]
fn a_failing_session_on_a_copy_of_a_builder_keeps_the_copied_statements() {
    let mut builder = BuilderStageInfo::from(new_stage().finalize().expect("valid IR"));
    let _savepoint = builder.savepoint();
    builder.statement().definition(BuilderDialect::Nop).new();
    let mut copy = StageInfo::default();
    *copy = (*builder).clone();
    let before = snapshot(&copy);
    assert_eq!(copy.statement_arena().len(), 1);
    let failed: Result<(), FinalizeError> =
        copy.try_with_builder(|_| Err(FinalizeError::MalformedIR(Vec::new())));
    failed.expect_err("the session fails");
    assert_eq!(snapshot(&copy), before);
    copy.with_builder(|_| ())
        .expect("an empty session succeeds");
    assert_eq!(snapshot(&copy), before);
}

/// A clone of the builder's arenas carries none of its open frames. Put in
/// place of the builder, it must not pass for the builder the session lent,
/// or the session would commit without the original SSA arena.
#[test]
#[should_panic(expected = "the builder lent to this session was replaced")]
fn a_session_that_puts_a_clone_of_its_arenas_in_place_panics() {
    let (mut stage, _, _) = stage_with_x();
    let _ = stage.with_builder(|b| {
        let mut copy = StageInfo::default();
        *copy = (**b).clone();
        *b = BuilderStageInfo::from(copy);
    });
}

/// A dialect's code runs after the closure returns, while the session's
/// metadata is derived. A panic there undoes the session and resumes, as a
/// panic in the closure does, instead of losing the stage.
#[test]
fn a_panic_while_ending_a_session_undoes_it() {
    let (mut stage, _, _) = stage_with_x();
    let before = snapshot(&stage);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = stage.with_builder(|b| {
            // Not placed in a block: building one would read its operands
            // inside the closure.
            b.statement()
                .definition(BuilderDialect::PanicsOnArguments)
                .new();
        });
    }));
    let payload = caught.expect_err("the panic must not be swallowed");
    assert_eq!(
        payload.downcast_ref::<&'static str>(),
        Some(&"PanicsOnArguments has no operands"),
    );
    assert_unchanged(&mut stage, &before);
}

#[test]
fn a_savepoint_left_open_does_not_look_like_a_replaced_builder() {
    let (mut stage, x, _) = stage_with_x();
    stage
        .with_builder(|b| {
            let _open = b.savepoint();
            b.statement().definition(BuilderDialect::Use(x)).new();
        })
        .expect("the session builds valid IR");
    assert_eq!(x.expect_info(&stage).uses().len(), 2);
}
