//! Region frames: a body whose statements the driver is emitting.
use chumsky::span::SimpleSpan;
use kirin_ir::{Block, DiGraph, Dialect, Statement, UnGraph};

use super::bodies::{Body, OpenBody, OpenKind};
use super::driver::Frame;
use crate::ast::{Parsed, Region, check_graph_member};
use crate::traits::{EmitContext, EmitError};

/// What a region's statements become.
pub(super) enum Target {
    Block { block: Block, scoped: bool },
    DiGraph(DiGraph),
    UnGraph(UnGraph),
}

pub(super) fn region_frame<'p, O, L: Dialect>(
    parsed: &'p Parsed<'_, O>,
    open: OpenBody<L>,
    inherited: Option<usize>,
) -> Frame<'p, O, L> {
    let (target, region, forward) = match open.kind {
        OpenKind::Cfg { stubs, members } => {
            return Frame::Cfg {
                stubs,
                members: members.into_iter(),
                blocks: Vec::new(),
                forward: inherited,
            };
        }
        OpenKind::Block { block, region } => (
            Target::Block {
                block,
                scoped: true,
            },
            region,
            inherited,
        ),
        OpenKind::DiGraph {
            graph,
            region,
            forward,
        } => (Target::DiGraph(graph), region, forward),
        OpenKind::UnGraph {
            graph,
            region,
            forward,
        } => (Target::UnGraph(graph), region, Some(forward)),
    };
    Frame::Region {
        target,
        region,
        statements: parsed.region(&region).statements.iter(),
        emitted: Vec::new(),
        edge: None,
        forward,
    }
}

pub(super) fn close_region<O, L: Dialect>(
    parsed: &Parsed<'_, O>,
    ctx: &mut EmitContext<'_, L>,
    target: Target,
    region: Region,
    emitted: Vec<(Statement, Option<SimpleSpan>)>,
) -> Result<Body, EmitError> {
    match target {
        Target::Block { block, scoped } => {
            let mut statements = Vec::new();
            let mut terminator = None;
            for (statement, _) in emitted {
                let is_terminator = ctx
                    .stage
                    .statement_arena()
                    .get(statement)
                    .expect("statement should exist")
                    .definition()
                    .is_terminator();
                if is_terminator {
                    terminator = Some(statement);
                } else {
                    statements.push(statement);
                }
            }
            ctx.stage
                .attach_statements_to_block(block, &statements, terminator);
            if scoped {
                ctx.pop_scope();
            }
            Ok(Body::Block(block))
        }
        Target::DiGraph(graph) => {
            let mut nodes = Vec::with_capacity(emitted.len());
            for (statement, _) in emitted {
                check_graph_member(ctx, statement, "digraph", None)?;
                nodes.push(statement);
            }
            let yields = parsed
                .region(&region)
                .yields
                .iter()
                .map(|name| {
                    ctx.lookup_ssa(name.value)
                        .ok_or_else(|| EmitError::UndefinedSSA(name.value.to_string()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            if let Some(name) = ctx.undefined_forward_reference() {
                return Err(EmitError::UndefinedSSA(name.to_owned()));
            }
            ctx.pop_scope();
            ctx.stage.attach_nodes_to_digraph(graph, &nodes, &yields);
            Ok(Body::DiGraph(graph))
        }
        Target::UnGraph(graph) => {
            let (mut edges, mut nodes) = (Vec::new(), Vec::new());
            for (statement, edge) in emitted {
                check_graph_member(ctx, statement, "ungraph", Some(edge.is_some()))?;
                if edge.is_some() {
                    edges.push(statement);
                } else {
                    nodes.push(statement);
                }
            }
            if let Some(name) = ctx.undefined_forward_reference() {
                return Err(EmitError::UndefinedSSA(name.to_owned()));
            }
            ctx.pop_scope();
            ctx.stage.attach_nodes_to_ungraph(graph, &edges, &nodes);
            Ok(Body::UnGraph(graph))
        }
    }
}
