//! Graph traversal must see the same IR through either storage choice.
mod common;

use common::{BuilderDialect as Op, TestType, make_split, make_wire, new_stage};
use kirin_ir::{
    Finding, IRMap, InsertionPoint, MutationEvent, Rewriter, SSAValue, VerifyError, verify_derived,
};
use std::borrow::Cow;

fn directed(retain: bool) -> Vec<MutationEvent> {
    let mut b = new_stage();
    let (source, x, y) = make_split(&mut b);
    let reader = b.statement().definition(Op::Add(x, x)).new();
    let foreign = b.statement().definition(Op::Use(x)).new();
    b.block().stmt(foreign).new();
    let builder = b
        .digraph()
        .node(reader)
        .node(source)
        .port(TestType::I32)
        .capture(TestType::I32)
        .yield_value(x);
    let g = if retain {
        builder
    } else {
        builder.without_topology()
    }
    .new();
    let mut stage = b.finalize().unwrap();
    let view = g.view(&stage).unwrap();
    assert_eq!(view.graph().is_some(), retain);
    assert_eq!(view.node_idx_of(source).is_some(), retain);
    assert_eq!(view.inputs(reader).collect::<Vec<_>>(), [x, x]);
    assert_eq!(view.inputs(foreign).count(), 0);
    assert_eq!(
        view.consumers(x).collect::<Vec<_>>(),
        [(reader, 0), (reader, 1)]
    );
    assert_eq!(view.predecessors(reader).collect::<Vec<_>>(), [source; 2]);
    assert_eq!(view.successors(source).collect::<Vec<_>>(), [reader; 2]);
    assert_eq!(view.edges().collect::<Vec<_>>(), [(source, reader, x); 2]);
    assert_eq!(view.yields(), [x]);
    let port: SSAValue = view.edge_ports()[0].into();
    let capture: SSAValue = view.capture_ports()[0].into();
    assert_eq!(view.producer(capture), None);
    {
        let topology = view.materialize();
        assert_eq!(matches!(topology, Cow::Borrowed(_)), retain);
        assert_eq!(topology.edge_count(), 2);
        let order = petgraph::algo::toposort(topology.as_ref(), None).unwrap();
        assert_eq!([topology[order[0]], topology[order[1]]], [source, reader]);
    }
    assert_eq!(view.graph().is_some(), retain);
    let mut rw = Rewriter::new(&mut stage);
    rw.replace_operand(reader, 1, port).unwrap();
    rw.replace_yield(g, 0, y).unwrap();
    rw.create(InsertionPoint::DiGraph(g), Op::Add(capture, y))
        .unwrap();
    let view = g.view(rw.stage()).unwrap();
    assert_eq!(view.inputs(reader).collect::<Vec<_>>(), [x, port]);
    assert_eq!(view.edges().count(), 2);
    assert_eq!(view.yields(), [y]);
    verify_derived(rw.stage()).unwrap();
    rw.erase_digraph_members(g, &[reader]).unwrap();
    assert_eq!(g.view(rw.stage()).unwrap().materialize().edge_count(), 1);
    verify_derived(rw.stage()).unwrap();
    rw.into_events()
}

fn undirected(retain: bool) -> Vec<MutationEvent> {
    let mut b = new_stage();
    let (edge, wire) = make_wire(&mut b);
    let (open, unused) = make_wire(&mut b);
    let node = b.statement().definition(Op::Gate(wire, wire)).new();
    let external = b.statement().definition(Op::Use(wire)).new();
    b.block().stmt(external).new();
    let builder = b
        .ungraph()
        .edge(edge)
        .edge(open)
        .port(TestType::Qubit)
        .capture(TestType::I32)
        .node(node);
    let g = if retain {
        builder
    } else {
        builder.without_topology()
    }
    .new();
    let mut stage = b.finalize().unwrap();
    let view = g.view(&stage).unwrap();
    let port = SSAValue::from(view.edge_ports()[0]);
    let capture = SSAValue::from(view.capture_ports()[0]);
    assert_eq!(view.wires().collect::<Vec<_>>(), [port, wire, unused]);
    assert_eq!(
        view.endpoints(wire).collect::<Vec<_>>(),
        [(node, 0), (node, 1)]
    );
    assert_eq!(view.edges().collect::<Vec<_>>(), [(node, node, wire)]);
    assert_eq!(view.edge_statements().collect::<Vec<_>>(), [edge, open]);
    assert_eq!(view.materialize().node_count(), 1);
    assert!(!view.is_wire(capture));
    assert_eq!(view.graph().is_some(), retain);
    let mut rw = Rewriter::new(&mut stage);
    let new = rw
        .create(InsertionPoint::UnGraph(g), Op::Gate(port, capture))
        .unwrap();
    rw.replace_operand(node, 1, port).unwrap();
    let view = g.view(rw.stage()).unwrap();
    assert_eq!(view.endpoints(port).count(), 2);
    assert_eq!(view.endpoints(capture).count(), 0);
    assert_eq!(view.consumers(capture).collect::<Vec<_>>(), [(new, 1)]);
    assert_eq!(view.endpoints(wire).count(), 1);
    assert_eq!(
        view.materialize()
            .edge_weights()
            .copied()
            .collect::<Vec<_>>(),
        [port]
    );
    verify_derived(rw.stage()).unwrap();
    rw.replace_operand(new, 1, port).unwrap();
    assert_eq!(g.view(rw.stage()).unwrap().endpoints(port).count(), 3);
    let Err(VerifyError::Derive(error)) = verify_derived(rw.stage()) else {
        panic!("a third wire endpoint must be rejected")
    };
    assert!(
        matches!(error.findings(), [Finding::UnGraphDegreeExceeded {value,..}] if *value == port)
    );
    rw.replace_operand(new, 1, wire).unwrap();
    assert_eq!(g.view(rw.stage()).unwrap().edges().count(), 2);
    rw.erase_statement(new).unwrap();
    rw.erase_statement(open).unwrap();
    let view = g.view(rw.stage()).unwrap();
    assert_eq!(view.graph().is_some(), retain);
    assert_eq!(view.edges().count(), 0);
    assert_eq!(view.materialize().edge_count(), 0);
    verify_derived(rw.stage()).unwrap();
    rw.into_events()
}

#[test]
fn queries_and_topology_events_agree_across_storage_modes() {
    assert_eq!(directed(true), directed(false));
    assert_eq!(undirected(true), undirected(false));
}

#[test]
fn cloning_preserves_each_bodys_choice() {
    let mut b = new_stage();
    let (source, x, _) = make_split(&mut b);
    let reader = b.statement().definition(Op::Use(x)).new();
    let dg = b
        .digraph()
        .without_topology()
        .node(source)
        .node(reader)
        .new();
    let (edge, wire) = make_wire(&mut b);
    let node = b.statement().definition(Op::Gate(wire, wire)).new();
    let ug = b.ungraph().without_topology().edge(edge).node(node).new();
    let owner = b.statement().definition(Op::OwnGraphs(dg, ug)).new();
    let mut stage = b.finalize().unwrap();
    let mut rw = Rewriter::new(&mut stage);
    let copy = rw.clone_statement(owner, &mut IRMap::default()).unwrap();
    let &Op::OwnGraphs(dg, ug) = copy.definition(rw.stage()) else {
        unreachable!()
    };
    assert!(dg.view(rw.stage()).unwrap().graph().is_none());
    assert!(ug.view(rw.stage()).unwrap().graph().is_none());
    assert_eq!(dg.view(rw.stage()).unwrap().edges().count(), 1);
    assert_eq!(ug.view(rw.stage()).unwrap().edges().count(), 1);
    verify_derived(rw.stage()).unwrap();
    drop(rw);
    assert!(dg.view(&stage).is_none());
    assert!(ug.view(&stage).is_none());
    verify_derived(&stage).unwrap();
}
