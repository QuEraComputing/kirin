//! `Rewriter::new_cfg`, `new_digraph` and `new_ungraph` make bodies owned by
//! nothing, to become a statement's body. Inserting a statement that names
//! one makes the statement its parent; one still unowned when the `Rewriter`
//! drops is tombstoned, and `Rewriter::erase_body` discards one earlier.

mod common;

use common::{BuilderDialect, TestType, cannot_insert, new_stage};
use kirin_ir::*;

/// `anchor = nop` in `outer`, whose argument `x` the new bodies read.
struct Fixture {
    stage: StageInfo<BuilderDialect>,
    anchor: Statement,
    x: SSAValue,
}

fn fixture() -> Fixture {
    let mut stage = new_stage();
    let anchor = stage.statement().definition(BuilderDialect::Nop).new();
    let outer = stage.block().argument(TestType::I32).stmt(anchor).new();
    let stage = stage.finalize().unwrap();
    let x = outer.expect_info(&stage).arguments()[0].into();
    Fixture { stage, anchor, x }
}

/// Fill `cfg` with `^a(i32): use(x); br ^b` and `^b: return`, returning
/// `(^a, ^b, use(x))`.
fn fill_cfg(
    rewriter: &mut Rewriter<'_, BuilderDialect>,
    cfg: CFG,
    x: SSAValue,
) -> (Block, Block, Statement) {
    let a = rewriter.append_block(cfg, [TestType::I32]).unwrap();
    let b = rewriter.append_block(cfg, []).unwrap();
    let br = rewriter
        .create(
            InsertionPoint::Terminator(a),
            BuilderDialect::Branch(Successor::from_block(b)),
        )
        .unwrap();
    rewriter
        .create(InsertionPoint::Terminator(b), BuilderDialect::Return)
        .unwrap();
    let use_x = rewriter
        .create(InsertionPoint::Before(br), BuilderDialect::Use(x))
        .unwrap();
    (a, b, use_x)
}

fn uses_of(stage: &StageInfo<BuilderDialect>, value: SSAValue) -> usize {
    value.expect_info(stage).uses().len()
}

/// The statements `events` record as erased, in order; panics on any other
/// event.
fn erased_statements(events: &[MutationEvent]) -> Vec<Statement> {
    events
        .iter()
        .map(|event| match event {
            MutationEvent::ErasedStatement { stmt, .. } => *stmt,
            other => panic!("expected only erasures, got {other:?}"),
        })
        .collect()
}

#[test]
fn new_cfg_is_empty_and_records_no_event() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let cfg = rewriter.new_cfg();

    assert_eq!(cfg.blocks(rewriter.stage()).count(), 0);
    assert_eq!(
        rewriter.events(),
        [],
        "a CFG owned by nothing is not part of the IR yet"
    );
}

#[test]
fn inserted_statement_adopts_a_new_cfg() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let cfg = rewriter.new_cfg();
    let (a, b, use_x) = fill_cfg(&mut rewriter, cfg, f.x);

    let owner = rewriter
        .create(InsertionPoint::After(f.anchor), BuilderDialect::OwnCFG(cfg))
        .unwrap();
    assert_eq!(
        rewriter.events().last(),
        Some(&MutationEvent::CreatedStatement { stmt: owner })
    );
    assert_eq!(
        rewriter.create(InsertionPoint::After(owner), BuilderDialect::OwnCFG(cfg)),
        Err(RewriteError::BodyOwnedElsewhere(Body::CFG(cfg))),
        "the CFG has an owner now"
    );

    drop(rewriter);
    for block in [a, b] {
        assert!(block.get_info(&f.stage).is_some(), "an adopted CFG is kept");
    }
    assert!(use_x.get_info(&f.stage).is_some());
    assert_eq!(cfg.blocks(&f.stage).collect::<Vec<_>>(), [a, b]);
    assert_eq!(verify_derived(&f.stage), Ok(()));
}

#[test]
fn unowned_new_cfg_is_tombstoned_on_drop() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let cfg = rewriter.new_cfg();
    let (a, b, use_x) = fill_cfg(&mut rewriter, cfg, f.x);
    let arg: SSAValue = a.expect_info(rewriter.stage()).arguments()[0].into();
    assert_eq!(uses_of(rewriter.stage(), f.x), 1);
    drop(rewriter);

    assert!(cfg.get_info(&f.stage).is_none());
    for block in [a, b] {
        assert!(block.get_info(&f.stage).is_none());
    }
    assert!(use_x.get_info(&f.stage).is_none());
    assert!(arg.get_info(&f.stage).is_none());
    assert_eq!(uses_of(&f.stage, f.x), 0, "the use of x is dropped");
    assert_eq!(verify_derived(&f.stage), Ok(()));
}

#[test]
fn erase_body_discards_an_unowned_new_cfg() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let cfg = rewriter.new_cfg();
    let (a, b, use_x) = fill_cfg(&mut rewriter, cfg, f.x);
    let br = a.terminator(rewriter.stage()).unwrap();
    let ret = b.terminator(rewriter.stage()).unwrap();
    let events_before = rewriter.events().len();

    rewriter.erase_body(cfg).unwrap();
    // Each statement records its erasure, block by block, each block's
    // chain before its terminator; the CFG was in no CFG list, so no
    // block-list or CFG event.
    assert_eq!(
        erased_statements(&rewriter.events()[events_before..]),
        [use_x, br, ret]
    );
    assert!(cfg.get_info(rewriter.stage()).is_none());
    for block in [a, b] {
        assert!(block.get_info(rewriter.stage()).is_none());
    }
    assert_eq!(uses_of(rewriter.stage(), f.x), 0);
    drop(rewriter);
    assert_eq!(verify_derived(&f.stage), Ok(()));
}

#[test]
fn erase_body_rejects_a_new_cfg_still_referenced_from_outside() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);

    // An argument of its block read outside it.
    let cfg = rewriter.new_cfg();
    let (a, _, _) = fill_cfg(&mut rewriter, cfg, f.x);
    let arg: SSAValue = a.expect_info(rewriter.stage()).arguments()[0].into();
    let reader = rewriter
        .create(InsertionPoint::After(f.anchor), BuilderDialect::Use(arg))
        .unwrap();
    assert_eq!(
        rewriter.erase_body(cfg),
        Err(RewriteError::BlockArgumentInUse { block: a, index: 0 })
    );
    rewriter.erase_statement(reader).unwrap();

    // A block outside it branching into it.
    let source = rewriter.new_block([]);
    rewriter
        .create(
            InsertionPoint::Terminator(source),
            BuilderDialect::Branch(Successor::from_block(a)),
        )
        .unwrap();
    assert_eq!(
        rewriter.erase_body(cfg),
        Err(RewriteError::BlockHasPredecessors {
            block: a,
            pred: source
        })
    );
    assert!(
        cfg.get_info(rewriter.stage()).is_some(),
        "a rejected erase changes nothing"
    );
}

#[test]
fn a_statement_in_a_new_cfg_cannot_adopt_that_cfg() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let cfg = rewriter.new_cfg();
    let (_, _, use_x) = fill_cfg(&mut rewriter, cfg, f.x);

    assert_eq!(
        rewriter.create(InsertionPoint::After(use_x), BuilderDialect::OwnCFG(cfg)),
        Err(cannot_insert(
            InsertionPoint::After(use_x),
            RewriteError::BodyEnclosesOwner(Body::CFG(cfg))
        ))
    );
}

fn port_types(stage: &StageInfo<BuilderDialect>, ports: &[Port]) -> Vec<TestType> {
    ports
        .iter()
        .map(|&port| SSAValue::from(port).expect_info(stage).ty().clone())
        .collect()
}

#[test]
fn new_graphs_have_their_ports_and_record_no_event() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let dg = rewriter.new_digraph([TestType::I32, TestType::I64], [TestType::Any]);
    let ug = rewriter.new_ungraph([TestType::Qubit], []);

    let stage = rewriter.stage();
    let info = dg.expect_info(stage);
    assert_eq!(
        port_types(stage, info.edge_ports()),
        [TestType::I32, TestType::I64]
    );
    assert_eq!(port_types(stage, info.capture_ports()), [TestType::Any]);
    assert_eq!(info.nodes().count(), 0);
    assert_eq!(info.yields(), []);
    assert_eq!(info.parent(), None);
    let info = ug.expect_info(stage);
    assert_eq!(port_types(stage, info.edge_ports()), [TestType::Qubit]);
    assert_eq!(info.capture_ports(), []);
    assert_eq!(info.parent(), None);
    assert_eq!(
        rewriter.events(),
        [],
        "a graph owned by nothing is not part of the IR yet"
    );
}

/// Fill `dg` with `use(x)` and `ug` with a wire `w` and `gate(w, port0)`,
/// returning `(use(x), w's edge statement, gate)`.
fn fill_graphs(
    rewriter: &mut Rewriter<'_, BuilderDialect>,
    dg: DiGraph,
    ug: UnGraph,
    x: SSAValue,
) -> (Statement, Statement, Statement) {
    let use_x = rewriter
        .create(InsertionPoint::DiGraph(dg), BuilderDialect::Use(x))
        .unwrap();
    let w = rewriter.new_result(TestType::Qubit);
    let wire = rewriter
        .create(InsertionPoint::UnGraph(ug), BuilderDialect::Wire(w))
        .unwrap();
    let port: SSAValue = ug.expect_info(rewriter.stage()).edge_ports()[0].into();
    let gate = rewriter
        .create(
            InsertionPoint::UnGraph(ug),
            BuilderDialect::Gate(w.into(), port),
        )
        .unwrap();
    (use_x, wire, gate)
}

#[test]
fn inserted_statement_adopts_new_graphs() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let dg = rewriter.new_digraph([], []);
    let ug = rewriter.new_ungraph([TestType::Qubit], []);
    let members = fill_graphs(&mut rewriter, dg, ug, f.x);

    let owner = rewriter
        .create(
            InsertionPoint::After(f.anchor),
            BuilderDialect::OwnGraphs(dg, ug),
        )
        .unwrap();
    assert_eq!(
        rewriter.events().last(),
        Some(&MutationEvent::CreatedStatement { stmt: owner })
    );
    assert_eq!(dg.expect_info(rewriter.stage()).parent(), Some(owner));
    assert_eq!(ug.expect_info(rewriter.stage()).parent(), Some(owner));

    drop(rewriter);
    for stmt in [members.0, members.1, members.2] {
        assert!(stmt.get_info(&f.stage).is_some(), "adopted graphs are kept");
    }
    assert_eq!(verify_derived(&f.stage), Ok(()));
}

#[test]
fn unowned_new_graphs_are_tombstoned_on_drop() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let dg = rewriter.new_digraph([TestType::I32], []);
    let ug = rewriter.new_ungraph([TestType::Qubit], []);
    let members = fill_graphs(&mut rewriter, dg, ug, f.x);
    let ports: Vec<SSAValue> = [
        dg.expect_info(rewriter.stage()).ports(),
        ug.expect_info(rewriter.stage()).ports(),
    ]
    .concat()
    .into_iter()
    .map(SSAValue::from)
    .collect();
    assert_eq!(uses_of(rewriter.stage(), f.x), 1);
    drop(rewriter);

    assert!(dg.get_info(&f.stage).is_none());
    assert!(ug.get_info(&f.stage).is_none());
    for stmt in [members.0, members.1, members.2] {
        assert!(stmt.get_info(&f.stage).is_none());
    }
    for port in ports {
        assert!(port.get_info(&f.stage).is_none());
    }
    assert_eq!(uses_of(&f.stage, f.x), 0, "the use of x is dropped");
    assert_eq!(verify_derived(&f.stage), Ok(()));
}

#[test]
fn erase_body_discards_unowned_new_graphs() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let dg = rewriter.new_digraph([], []);
    let ug = rewriter.new_ungraph([TestType::Qubit], []);
    let (use_x, wire, gate) = fill_graphs(&mut rewriter, dg, ug, f.x);
    let events_before = rewriter.events().len();

    rewriter.erase_body(dg).unwrap();
    rewriter.erase_body(ug).unwrap();
    // Each member records its erasure; the graphs record no topology event.
    assert_eq!(
        erased_statements(&rewriter.events()[events_before..]),
        [use_x, wire, gate]
    );
    assert!(dg.get_info(rewriter.stage()).is_none());
    assert!(ug.get_info(rewriter.stage()).is_none());
    assert_eq!(uses_of(rewriter.stage(), f.x), 0);
    drop(rewriter);
    assert_eq!(verify_derived(&f.stage), Ok(()));
}

#[test]
fn erase_body_rejects_a_new_graph_whose_values_are_used_outside() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let dg = rewriter.new_digraph([TestType::I32], []);
    let port = dg.expect_info(rewriter.stage()).edge_ports()[0];

    // A port read outside the graph.
    let reader = rewriter
        .create(
            InsertionPoint::After(f.anchor),
            BuilderDialect::Use(port.into()),
        )
        .unwrap();
    assert_eq!(rewriter.erase_body(dg), Err(RewriteError::PortInUse(port)));
    rewriter.erase_statement(reader).unwrap();

    // A node's result read outside the graph.
    let r = rewriter.new_result(TestType::I32);
    let node = rewriter
        .create(
            InsertionPoint::DiGraph(dg),
            BuilderDialect::Compute(port.into(), r),
        )
        .unwrap();
    rewriter
        .create(
            InsertionPoint::After(f.anchor),
            BuilderDialect::Use(r.into()),
        )
        .unwrap();
    assert_eq!(
        rewriter.erase_body(dg),
        Err(RewriteError::StatementResultsInUse(node))
    );
    assert!(
        dg.get_info(rewriter.stage()).is_some(),
        "a rejected erase changes nothing"
    );
}

#[test]
fn a_new_digraph_gets_its_yields_from_set_yields() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let dg = rewriter.new_digraph([TestType::I32], []);
    let port: SSAValue = dg.expect_info(rewriter.stage()).edge_ports()[0].into();
    let r = rewriter.new_result(TestType::I32);
    rewriter
        .create(
            InsertionPoint::DiGraph(dg),
            BuilderDialect::Compute(port, r),
        )
        .unwrap();
    rewriter.set_yields(dg, [r]).unwrap();
    rewriter
        .create(
            InsertionPoint::After(f.anchor),
            BuilderDialect::OwnDiGraph(dg),
        )
        .unwrap();
    drop(rewriter);

    assert_eq!(dg.expect_info(&f.stage).yields(), [SSAValue::from(r)]);
    assert_eq!(verify_derived(&f.stage), Ok(()));
}

/// A CFG `nested` filled by [`fill_cfg`], whose entry block `^a` an
/// unowned block outside it branches to. Returns `(nested, ^a, source)`.
fn nested_cfg_with_outside_edge(
    rewriter: &mut Rewriter<'_, BuilderDialect>,
    x: SSAValue,
) -> (CFG, Block, Block) {
    let nested = rewriter.new_cfg();
    let (a, _, _) = fill_cfg(rewriter, nested, x);
    let source = rewriter.new_block([]);
    rewriter
        .create(
            InsertionPoint::Terminator(source),
            BuilderDialect::Branch(Successor::from_block(a)),
        )
        .unwrap();
    (nested, a, source)
}

#[test]
fn erase_body_rejects_a_cfg_with_an_edge_into_a_nested_block() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let (nested, a, source) = nested_cfg_with_outside_edge(&mut rewriter, f.x);

    // outer { host: own_cfg nested; return }
    let outer = rewriter.new_cfg();
    let host = rewriter.append_block(outer, []).unwrap();
    let ret = rewriter
        .create(InsertionPoint::Terminator(host), BuilderDialect::Return)
        .unwrap();
    rewriter
        .create(InsertionPoint::Before(ret), BuilderDialect::OwnCFG(nested))
        .unwrap();

    assert_eq!(
        rewriter.erase_body(outer),
        Err(RewriteError::BlockHasPredecessors {
            block: a,
            pred: source
        })
    );
    assert!(outer.get_info(rewriter.stage()).is_some());
    assert!(a.get_info(rewriter.stage()).is_some());
}

#[test]
fn erase_body_rejects_a_graph_with_an_edge_into_a_nested_block() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let (nested, a, source) = nested_cfg_with_outside_edge(&mut rewriter, f.x);

    // dg { member: own_cfg nested }
    let dg = rewriter.new_digraph([], []);
    rewriter
        .create(InsertionPoint::DiGraph(dg), BuilderDialect::OwnCFG(nested))
        .unwrap();

    assert_eq!(
        rewriter.erase_body(dg),
        Err(RewriteError::BlockHasPredecessors {
            block: a,
            pred: source
        })
    );
    assert!(dg.get_info(rewriter.stage()).is_some());
    assert!(a.get_info(rewriter.stage()).is_some());
}

#[test]
fn erase_digraph_members_rejects_a_member_with_an_edge_into_a_nested_block() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let (nested, a, source) = nested_cfg_with_outside_edge(&mut rewriter, f.x);

    let dg = rewriter.new_digraph([], []);
    let member = rewriter
        .create(InsertionPoint::DiGraph(dg), BuilderDialect::OwnCFG(nested))
        .unwrap();
    let events_before = rewriter.events().len();

    assert_eq!(
        rewriter.erase_digraph_members(dg, &[member]),
        Err(RewriteError::BlockHasPredecessors {
            block: a,
            pred: source
        })
    );
    assert_eq!(rewriter.events().len(), events_before);
    assert!(member.get_info(rewriter.stage()).is_some());
    assert!(a.get_info(rewriter.stage()).is_some());
}

#[test]
fn erase_statement_rejects_a_graph_member_with_an_edge_into_a_nested_block() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let (nested, a, source) = nested_cfg_with_outside_edge(&mut rewriter, f.x);

    let dg = rewriter.new_digraph([], []);
    let member = rewriter
        .create(InsertionPoint::DiGraph(dg), BuilderDialect::OwnCFG(nested))
        .unwrap();

    assert_eq!(
        rewriter.erase_statement(member),
        Err(RewriteError::BlockHasPredecessors {
            block: a,
            pred: source
        })
    );
    assert!(member.get_info(rewriter.stage()).is_some());
    assert!(a.get_info(rewriter.stage()).is_some());
}

#[test]
fn erase_body_counts_yields_of_the_erased_graph_as_inside_it() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let dg = rewriter.new_digraph([TestType::I32], []);
    let port: SSAValue = dg.expect_info(rewriter.stage()).edge_ports()[0].into();
    let r = rewriter.new_result(TestType::I32);
    let node = rewriter
        .create(
            InsertionPoint::DiGraph(dg),
            BuilderDialect::Compute(port, r),
        )
        .unwrap();
    // The node's result is used only by the graph's own yield.
    rewriter.set_yields(dg, [r]).unwrap();

    rewriter.erase_body(dg).unwrap();
    assert!(dg.get_info(rewriter.stage()).is_none());
    assert!(node.get_info(rewriter.stage()).is_none());
    drop(rewriter);
    assert_eq!(verify_derived(&f.stage), Ok(()));
}
