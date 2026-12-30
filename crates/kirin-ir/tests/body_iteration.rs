//! Structural iteration from a body handle without matching its representation.

mod common;

use std::collections::HashSet;

use common::{BuilderDialect as Op, TestType, make_compute, make_wire, new_stage};
use kirin_ir::{Body, GetInfo, HasArguments, HasResults, SSAValue, Successor};

#[test]
fn block_yields_arguments_then_chain_and_terminator_without_nested_bodies() {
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
    let inputs = body.inputs(&stage).unwrap();
    assert_eq!(inputs.len(), 2);
    assert!(inputs.eq(args.iter().copied().map(SSAValue::from)));
    let statements = body.statements(&stage).unwrap();
    assert_eq!(statements.len(), 3);
    assert!(statements.eq([nop, owner, ret]));
    assert_eq!(body.first_statement(&stage), Some(nop));
}

#[test]
fn cfg_yields_entry_arguments_and_holds_blocks_not_statements() {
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
    assert!(body.inputs(&stage).unwrap().eq([SSAValue::from(arg)]));
    assert_eq!(body.statements(&stage).unwrap().len(), 0);
    assert_eq!(body.first_statement(&stage), Some(b));
    assert_eq!(no_blocks.inputs(&stage).unwrap().len(), 0);
    assert_eq!(no_blocks.statements(&stage).unwrap().len(), 0);
}

#[test]
fn graphs_yield_all_ports_and_every_member_in_member_order() {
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
    for (body, ports, members) in [
        (
            Body::from(directed),
            directed.expect_info(&stage).ports(),
            vec![a, b],
        ),
        (
            Body::from(undirected),
            undirected.expect_info(&stage).ports(),
            vec![edge, c, d],
        ),
    ] {
        let inputs = body.inputs(&stage).unwrap();
        assert_eq!(inputs.len(), 2);
        assert!(
            inputs
                .rev()
                .eq(ports.iter().rev().copied().map(SSAValue::from))
        );
        let statements = body.statements(&stage).unwrap();
        assert_eq!(statements.len(), members.len());
        assert!(statements.eq(members));
    }
}

#[test]
fn dead_handles_yield_none() {
    let mut stage = new_stage();
    let nop = stage.statement().definition(Op::Nop).new();
    let block = stage.block().stmt(nop).new();
    let cfg = stage.cfg().add_block(block).new();
    let digraph = stage.digraph().new();
    let ungraph = stage.ungraph().new();
    let empty = new_stage().finalize().unwrap();
    for body in [
        Body::from(block),
        Body::from(cfg),
        Body::from(digraph),
        Body::from(ungraph),
    ] {
        assert!(body.inputs(&empty).is_none());
        assert!(body.statements(&empty).is_none());
        assert_eq!(body.first_statement(&empty), None);
    }
}

/// Visiting a CFG's blocks as block bodies, every operand in every body is
/// an input or a statement result at the same level.
#[test]
fn inputs_and_statements_cover_every_operand() {
    let mut stage = new_stage();
    // exit(p): use p; yield p
    let p = stage.block_argument().index(0);
    let use_p = stage.statement().definition(Op::Use(p)).new();
    let yield_p = stage.statement().definition(Op::Yield(p)).new();
    let exit = stage
        .block()
        .argument(TestType::I32)
        .stmt(use_p)
        .terminator(yield_p)
        .new();
    // entry(e): w = compute e; jump exit(w)
    let e = stage.block_argument().index(0);
    let (compute, w) = make_compute(&mut stage, e);
    let jump = stage
        .statement()
        .definition(Op::Branch(Successor::from_block(exit), vec![w]))
        .new();
    let entry = stage
        .block()
        .argument(TestType::I64)
        .stmt(compute)
        .terminator(jump)
        .new();
    let cfg = stage.cfg().add_block(entry).add_block(exit).new();

    let (edge, wire) = make_wire(&mut stage);
    let reader = stage.statement().definition(Op::Use(wire)).new();
    let ungraph = stage.ungraph().edge(edge).node(reader).new();
    let stage = stage.finalize().unwrap();

    let mut parts: Vec<Body> = cfg.blocks(&stage).map(Body::Block).collect();
    parts.push(Body::from(ungraph));
    let mut operands = 0;
    for part in parts {
        let mut defined: HashSet<SSAValue> = part.inputs(&stage).unwrap().collect();
        let statements: Vec<_> = part.statements(&stage).unwrap().collect();
        for stmt in &statements {
            let results = stmt.definition(&stage).results().copied();
            defined.extend(results.map(SSAValue::from));
        }
        for stmt in &statements {
            for &operand in stmt.definition(&stage).arguments() {
                operands += 1;
                assert!(defined.contains(&operand), "{operand:?} in {part:?}");
            }
        }
    }
    assert_eq!(operands, 5);
}
