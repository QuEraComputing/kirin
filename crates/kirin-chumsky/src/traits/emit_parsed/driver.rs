//! Emit a parsed statement and everything nested in it, children first, with
//! an explicit stack. Nesting depth costs heap, not stack.
//!
//! A statement's bodies are emitted before the statement itself, one after
//! another, each in a scope of its own. So a body sees the names defined
//! before its statement, and the statement's results become visible only
//! after its bodies, as SSA dominance requires.
use chumsky::span::SimpleSpan;
use kirin_ir::{Block, Dialect, Statement};

use super::bodies::{Bodies, Body, Member};
use super::frames::{Target, close_region, region_frame};
use crate::ast::{Parsed, Region, RegionStatement, open_block};
use crate::traits::{EmitContext, EmitError, HasParserEmitIR};

pub(super) enum Frame<'p, O, L: Dialect> {
    /// A statement whose bodies are being emitted.
    Statement {
        ast: &'p O,
        next: usize,
        bodies: Vec<Body>,
        forward: Option<usize>,
    },
    /// A body whose statements are being emitted.
    Region {
        target: Target,
        region: Region,
        statements: std::slice::Iter<'p, RegionStatement<O>>,
        emitted: Vec<(Statement, Option<SimpleSpan>)>,
        /// The `edge` keyword of the statement being emitted.
        edge: Option<SimpleSpan>,
        forward: Option<usize>,
    },
    /// A CFG whose blocks are being emitted.
    Cfg {
        stubs: Vec<Block>,
        members: std::vec::IntoIter<Member<L>>,
        blocks: Vec<Block>,
        forward: Option<usize>,
    },
}

/// Emit `parsed` and everything nested in it. On error, the scopes the
/// emission entered are left again.
pub(crate) fn emit_parsed<'t, L: HasParserEmitIR<'t>>(
    parsed: &Parsed<'t, L::Output>,
    ctx: &mut EmitContext<'_, L>,
) -> Result<Statement, EmitError> {
    let depth = ctx.scope_depth();
    let outer = ctx.forward_references();
    let result = drive::<L>(parsed, ctx, outer);
    while ctx.scope_depth() > depth {
        ctx.pop_scope();
    }
    ctx.set_forward_references(outer);
    result
}

fn drive<'t, L: HasParserEmitIR<'t>>(
    parsed: &Parsed<'t, L::Output>,
    ctx: &mut EmitContext<'_, L>,
    outer: Option<usize>,
) -> Result<Statement, EmitError> {
    let mut stack: Vec<Frame<'_, L::Output, L>> = vec![Frame::Statement {
        ast: parsed.root(),
        next: 0,
        bodies: Vec::new(),
        forward: outer,
    }];
    loop {
        let frame = stack.last_mut().expect("the root frame returns");
        match frame {
            Frame::Statement {
                ast, next, forward, ..
            } => {
                if let Some(open) = L::open_body(ast, *next, ctx)? {
                    *next += 1;
                    let forward = *forward;
                    stack.push(region_frame(parsed, open, forward));
                    continue;
                }
                let Some(Frame::Statement {
                    ast,
                    bodies,
                    forward,
                    ..
                }) = stack.pop()
                else {
                    unreachable!()
                };
                ctx.set_forward_references(forward);
                let statement = L::emit_statement(ast, ctx, &mut Bodies(bodies.into_iter()))?;
                match stack.last_mut() {
                    None => return Ok(statement),
                    Some(Frame::Region { emitted, edge, .. }) => {
                        emitted.push((statement, edge.take()));
                    }
                    Some(_) => unreachable!("statements belong to regions"),
                }
            }
            Frame::Region {
                statements,
                edge,
                forward,
                ..
            } => {
                if let Some(next) = statements.next() {
                    *edge = next.edge;
                    let forward = *forward;
                    stack.push(Frame::Statement {
                        ast: &next.statement.value,
                        next: 0,
                        bodies: Vec::new(),
                        forward,
                    });
                    continue;
                }
                let Some(Frame::Region {
                    target,
                    region,
                    emitted,
                    ..
                }) = stack.pop()
                else {
                    unreachable!()
                };
                // A graph leaves unresolved forward references to the body
                // its statement is in, if that body allows them.
                let outer = match stack.last() {
                    Some(Frame::Statement { forward, .. }) => *forward,
                    _ => None,
                };
                let body = close_region(parsed, ctx, target, region, emitted, outer)?;
                match (stack.last_mut(), body) {
                    (Some(Frame::Cfg { blocks, .. }), Body::Block(block)) => blocks.push(block),
                    (Some(Frame::Statement { bodies, .. }), body) => bodies.push(body),
                    _ => unreachable!("bodies belong to statements"),
                }
            }
            Frame::Cfg {
                members, forward, ..
            } => {
                if let Some((name, arguments, region)) = members.next() {
                    let forward = *forward;
                    let block = open_block(ctx, name, &arguments)?;
                    stack.push(Frame::Region {
                        target: Target::Block {
                            block,
                            scoped: false,
                        },
                        region,
                        statements: parsed.region(&region).statements.iter(),
                        emitted: Vec::new(),
                        edge: None,
                        forward,
                    });
                    continue;
                }
                let Some(Frame::Cfg { stubs, blocks, .. }) = stack.pop() else {
                    unreachable!()
                };
                // Branches name the stubs, so move each block into its stub.
                for (&stub, &real) in stubs.iter().zip(&blocks) {
                    ctx.stage.remap_block_identity(stub, real);
                }
                ctx.pop_scope();
                let mut builder = ctx.stage.cfg();
                for block in stubs {
                    builder = builder.add_block(block);
                }
                let cfg = builder.new();
                match stack.last_mut() {
                    Some(Frame::Statement { bodies, .. }) => bodies.push(Body::CFG(cfg)),
                    _ => unreachable!("bodies belong to statements"),
                }
            }
        }
    }
}
