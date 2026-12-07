use kirin_ir::{Dialect, IsEdge};

use super::{Block, CFG, DiGraph, Spanned, UnGraph};
use crate::traits::{EmitContext, EmitError, EmitIR};

/// A body of any of the four kinds, parsed for a `Body` field.
///
/// The keyword at the start of the text picks the variant: `block`, `cfg`,
/// `digraph` or `ungraph`. A one-block CFG therefore stays a CFG, and a
/// `block` body stays a Block.
#[derive(Debug, Clone, PartialEq)]
pub enum Body<'src, TypeOutput, StmtOutput> {
    Block(Spanned<Block<'src, TypeOutput, StmtOutput>>),
    CFG(CFG<'src, TypeOutput, StmtOutput>),
    DiGraph(DiGraph<'src, TypeOutput, StmtOutput>),
    UnGraph(UnGraph<'src, TypeOutput, StmtOutput>),
}

impl<'src, TypeOutput, StmtOutput> Body<'src, TypeOutput, StmtOutput> {
    /// Emit the body into the IR and return its handle as a [`kirin_ir::Body`].
    pub fn emit_with<IR>(
        &self,
        ctx: &mut EmitContext<'_, IR>,
        emit_statement: &impl for<'ctx> Fn(
            &StmtOutput,
            &mut EmitContext<'ctx, IR>,
        ) -> Result<kirin_ir::Statement, EmitError>,
    ) -> Result<kirin_ir::Body, EmitError>
    where
        IR: Dialect + IsEdge,
        IR::Type: Clone,
        TypeOutput: EmitIR<IR, Output = IR::Type>,
    {
        Ok(match self {
            Body::Block(block) => block.value.emit_with(ctx, emit_statement)?.into(),
            Body::CFG(cfg) => cfg.emit_with(ctx, emit_statement)?.into(),
            Body::DiGraph(graph) => graph.emit_with(ctx, emit_statement)?.into(),
            Body::UnGraph(graph) => graph.emit_with(ctx, emit_statement)?.into(),
        })
    }
}
