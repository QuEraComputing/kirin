mod common;

use common::{BuilderDialect, TestType, make_split, new_stage};
use kirin_ir::{FinalizeError, GetInfo, Rewriter, SSAKind, SSAValue, StageInfo, verify_derived};

#[test]
fn resolved_kinds_keep_slot_positions_across_holes() {
    let mut builder = new_stage();
    let placeholder = builder.graph_port().index(0);
    let read = builder
        .statement()
        .definition(BuilderDialect::Add(placeholder, placeholder))
        .new();
    let dg = builder.digraph().port(TestType::I32).node(read).new();
    let (split, a, b) = make_split(&mut builder);
    let stub = builder.block().new();
    let real = builder.block().argument(TestType::I32).stmt(split).new();
    builder.remap_block_identity(stub, real);

    let stage = builder.finalize().unwrap();
    let index = stage.ssa_kind_index();
    assert!(index.get(placeholder).is_none());
    assert!(index.get(stage.ssa_arena().next_id()).is_none());
    assert_eq!(index.get(a), Some(&SSAKind::Result(split, 0)));
    assert_eq!(index.get(b), Some(&SSAKind::Result(split, 1)));
    let arg = stub.expect_info(&stage).arguments()[0];
    assert_eq!(index.get(arg), Some(&SSAKind::BlockArgument(stub, 0)));
    let port = dg.expect_info(&stage).edge_ports()[0];
    assert_eq!(index.get(port), Some(port.expect_info(&stage).kind()));
    assert_eq!(port.expect_info(index.stage()).uses().len(), 2);
    assert_eq!(
        index.storage_bytes(),
        stage.ssa_arena().len() * size_of::<Option<SSAKind>>()
    );
    verify_derived(&stage).unwrap();
}

#[test]
fn rebuilding_after_rewrites_tracks_tombstones_and_new_results() {
    let mut builder = new_stage();
    let (split, a, b) = make_split(&mut builder);
    let read = builder
        .statement()
        .definition(BuilderDialect::Add(a, a))
        .new();
    let _block = builder.block().stmt(split).stmt(read).new();
    let mut stage = builder.finalize().unwrap();
    let kinds = stage.ssa_kind_index();
    assert_eq!(kinds.get(a), Some(&SSAKind::Result(split, 0)));

    let mut rw = Rewriter::new(&mut stage);
    assert_eq!(rw.replace_all_uses(a, b).unwrap(), 2);
    assert_eq!(b.expect_info(rw.stage()).uses().len(), 2);
    rw.erase_statement(read).unwrap();
    rw.erase_statement(split).unwrap();
    let unbound = rw.new_result(TestType::I32);
    assert_eq!(rw.stage().ssa_kind_index().get(unbound), None);
    drop(rw);

    let (next, c, d) = stage.with_builder(|builder| {
        let results = make_split(builder);
        let _block = builder.block().stmt(results.0).new();
        results
    });
    let kinds = stage.ssa_kind_index();
    for id in [a, b, SSAValue::from(unbound)] {
        assert_eq!(kinds.get(id), None);
    }
    assert_eq!(kinds.get(c), Some(&SSAKind::Result(next, 0)));
    assert_eq!(kinds.get(d), Some(&SSAKind::Result(next, 1)));
    verify_derived(&stage).unwrap();
}

#[test]
fn unresolved_values_do_not_gain_a_definition() {
    let mut builder = new_stage();
    let unresolved = builder.block_argument().index(0);
    assert!(
        matches!(builder.finalize(), Err(FinalizeError::UnresolvedSSA(id)) if id == unresolved)
    );
    let mut stage = StageInfo::<BuilderDialect>::default();
    assert_eq!(stage.ssa_kind_index().storage_bytes(), 0);
    let missing = stage.with_builder(|builder| builder.block_argument().index(0));
    assert!(stage.ssa_arena().get(missing).unwrap().is_none());
    assert_eq!(stage.ssa_kind_index().get(missing), None);
}
