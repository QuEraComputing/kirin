//! Structural iteration from a body handle without matching its representation.

mod common;

use common::{BuilderDialect as Op, TestType, make_wire, new_stage};
use kirin_ir::{Body, GetInfo, SSAValue};

#[test]
fn block_chain_omits_terminator_and_nested_bodies() {
    let mut stage = new_stage();
    let child = stage.statement().definition(Op::Nop).new();
    let inner = stage.digraph().node(child).new();
    let owner = stage.statement().definition(Op::OwnDiGraph(inner)).new();
    let nop = stage.statement().definition(Op::Nop).new();
    let ret = stage.statement().definition(Op::Return).new();
    let block = stage
        .block()
        .argument(TestType::I32)
        .argument(TestType::I64)
        .stmt(nop)
        .stmt(owner)
        .terminator(ret)
        .new();
    let stage = stage.finalize().unwrap();
    let body = Body::from(block);
    let args = block.expect_info(&stage).arguments();
    assert!(
        body.inputs(&stage)
            .eq(args.iter().copied().map(SSAValue::from))
    );
    assert!(body.statements(&stage).eq([nop, owner]));
}

#[test]
fn cfg_uses_entry_arguments_and_visits_blocks_in_layout_order() {
    let mut stage = new_stage();
    let a = stage.statement().definition(Op::Nop).new();
    let b = stage.statement().definition(Op::Nop).new();
    let ret = stage.statement().definition(Op::Return).new();
    let last = stage.block().argument(TestType::I32).stmt(a).new();
    let empty = stage.block().terminator(ret).new();
    let entry = stage.block().argument(TestType::I64).stmt(b).new();
    let cfg = stage
        .cfg()
        .add_block(entry)
        .add_block(empty)
        .add_block(last)
        .new();
    let no_blocks = Body::from(stage.cfg().new());
    let stage = stage.finalize().unwrap();
    let body = Body::from(cfg);
    let arg = entry.expect_info(&stage).arguments()[0];
    assert!(body.inputs(&stage).eq([SSAValue::from(arg)]));
    assert!(body.statements(&stage).eq([b, a]));
    assert_eq!(no_blocks.inputs(&stage).next(), None);
    assert_eq!(no_blocks.statements(&stage).next(), None);
}

#[test]
fn graphs_include_captures_and_visit_only_nodes_in_member_order() {
    let mut stage = new_stage();
    let a = stage.statement().definition(Op::Nop).new();
    let b = stage.statement().definition(Op::Nop).new();
    let directed = stage
        .digraph()
        .port(TestType::I32)
        .capture(TestType::I64)
        .node(b)
        .node(a)
        .new();
    let (edge, wire) = make_wire(&mut stage);
    let c = stage.statement().definition(Op::Use(wire)).new();
    let d = stage.statement().definition(Op::Use(wire)).new();
    let undirected = stage
        .ungraph()
        .port(TestType::Qubit)
        .capture(TestType::I32)
        .edge(edge)
        .node(d)
        .node(c)
        .new();
    let stage = stage.finalize().unwrap();
    for (body, ports, nodes) in [
        (
            Body::from(directed),
            directed.expect_info(&stage).ports(),
            [a, b],
        ),
        (
            Body::from(undirected),
            undirected.expect_info(&stage).ports(),
            [c, d],
        ),
    ] {
        assert!(
            body.inputs(&stage)
                .eq(ports.iter().copied().map(SSAValue::from))
        );
        assert!(body.statements(&stage).eq(nodes));
    }
}
