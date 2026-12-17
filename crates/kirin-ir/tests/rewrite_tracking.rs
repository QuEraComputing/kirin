//! A standalone edit has the same invalidation and cleanup under every sink.

mod common;

use common::{BuilderDialect, TestType, make_compute, make_split, new_stage};
use kirin_ir::*;

#[test]
fn partial_redirect_invalidates_even_if_only_a_yield_moves() {
    let mut builder = new_stage();
    let (split, x, y) = make_split(&mut builder);
    let _outer = builder.block().stmt(split).new();
    let (a, old) = make_compute(&mut builder, x);
    let (b, new) = make_compute(&mut builder, y);
    let user = builder
        .statement()
        .definition(BuilderDialect::Add(old, old))
        .new();
    let graph = builder
        .digraph()
        .node(a)
        .node(b)
        .node(user)
        .yield_value(old)
        .new();
    let mut stage = builder.finalize().unwrap();

    let mut rw = Rewriter::without_events(&mut stage);
    let unbound = rw.new_result(TestType::I32);
    assert!(rw.replace_operand(user, 2, new).is_err());
    assert_eq!(rw.replace_operand(user, 0, old), Ok(old));
    assert_eq!(rw.replace_uses_if(old, new, |_, _| false), Ok(0));
    assert!(!rw.edited());

    // No ReplacedUses or ChangedOperands event covers this change.
    assert_eq!(
        rw.replace_uses_if(old, new, |_, site| matches!(site, Use::DiGraphYield { .. })),
        Ok(1)
    );
    assert!(rw.edited());
    drop(rw);
    assert!(unbound.get_info(&stage).is_none());
    assert_eq!(graph.expect_info(&stage).yields(), [new]);
    verify_derived(&stage).unwrap();

    let mut rw = Rewriter::without_events(&mut stage);
    assert_eq!(rw.replace_all_uses(old, new), Ok(2));
    assert_eq!(rw.replace_all_uses(old, new), Ok(0));
    assert!(rw.edited());
    drop(rw);
    assert_eq!(user.definition(&stage), &BuilderDialect::Add(new, new));
    assert!(
        graph
            .expect_info(&stage)
            .graph()
            .edge_weights()
            .all(|&v| v == new)
    );
    verify_derived(&stage).unwrap();
}

fn detached_edit<S: MutationSink>(rw: &mut Rewriter<'_, BuilderDialect, S>) -> (Block, Statement) {
    let body = rw.new_block([TestType::I32, TestType::I32]);
    let args = body.expect_info(rw.stage()).arguments();
    let old = SSAValue::from(args[0]);
    let new = SSAValue::from(args[1]);
    assert!(!rw.edited());
    let stmt = rw
        .create(InsertionPoint::Terminator(body), BuilderDialect::Yield(old))
        .unwrap();
    assert!(rw.edited());
    assert_eq!(rw.replace_all_uses(old, new), Ok(1));
    (body, stmt)
}

#[test]
fn listener_receives_the_log_including_cleanup_on_normal_drop() {
    let mut reference = new_stage().finalize().unwrap();
    let mut rw = Rewriter::new(&mut reference);
    let (_, stmt) = detached_edit(&mut rw);
    let log = rw.into_events();
    assert!(
        matches!(log.last(), Some(MutationEvent::ErasedStatement { stmt: erased, .. }) if *erased == stmt)
    );

    let mut stage = new_stage().finalize().unwrap();
    let mut heard = Vec::new();
    let (body, stmt) = detached_edit(&mut Rewriter::with_sink(&mut stage, |event| {
        heard.push(event)
    }));
    assert_eq!(heard, log);
    assert!(body.get_info(&stage).is_none());
    assert!(stmt.get_info(&stage).is_none());
    verify_derived(&stage).unwrap();

    let (body, stmt) = detached_edit(&mut Rewriter::without_events(&mut stage));
    assert!(body.get_info(&stage).is_none());
    assert!(stmt.get_info(&stage).is_none());
    verify_derived(&stage).unwrap();
}

#[test]
fn unwinding_skips_detached_cleanup_and_its_notifications() {
    let mut stage = new_stage().finalize().unwrap();
    let mut heard = Vec::new();
    let mut detached = None;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut rw = Rewriter::with_sink(&mut stage, |event| heard.push(event));
        detached = Some(detached_edit(&mut rw));
        panic!("abandon the stage")
    }));
    assert!(result.is_err());
    let (body, stmt) = detached.unwrap();
    assert!(stmt.get_info(&stage).is_some());
    assert!(body.get_info(&stage).is_some());
    assert!(matches!(
        heard.last(),
        Some(MutationEvent::ReplacedUses { .. })
    ));
}
