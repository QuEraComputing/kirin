use kirin_ir::{Dialect, IsEdge, SSAValue};

use super::{Region, Spanned};
use crate::traits::{EmitContext, EmitError, EmitIR, OpenBody};

/// A graph header containing the name, ports, and optional captures.
///
/// Represents syntax like: `^dg0(%p0: Type, %p1: Type) capture(%theta: f64)`
#[derive(Debug, Clone, PartialEq)]
pub struct GraphHeader<'src, TypeOutput> {
    /// The graph label name (without `^` prefix).
    pub name: Spanned<&'src str>,
    /// Edge port arguments.
    pub ports: Vec<Spanned<super::BlockArgument<'src, TypeOutput>>>,
    /// Capture arguments (optional).
    pub captures: Vec<Spanned<super::BlockArgument<'src, TypeOutput>>>,
}

/// Name visibility and SSA dominance for a directed graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphScope {
    /// Inherit the parent context and allow forward references.
    Shared,
    /// Start with just the ports and resolve locals in statement order.
    Isolated,
}

/// A directed graph body: a header and its statements as a [`Region`].
///
/// Represents syntax like:
/// ```text
/// digraph ^dg0(%p0: Type) capture(%theta: f64) {
///   %0 = constant 1;
///   %1 = add %p0, %0;
///   yield %1;
/// }
/// ```
///
/// Fields are flat so a format can project the pieces to different places.
#[derive(Debug, Clone, PartialEq)]
pub struct DiGraph<'src, TypeOutput> {
    /// The graph label name (without `^` prefix). `None` in projection mode.
    pub name: Option<Spanned<&'src str>>,
    /// Edge port arguments.
    pub ports: Vec<Spanned<super::BlockArgument<'src, TypeOutput>>>,
    /// Capture arguments.
    pub captures: Vec<Spanned<super::BlockArgument<'src, TypeOutput>>>,
    /// The statements and yields, parsed after the statement that owns them.
    pub body: Region,
}

impl<'src, TypeOutput: kirin_ir::Placeholder> DiGraph<'src, TypeOutput> {
    /// An unnamed ordered body for a handwritten parser, with untyped ports.
    /// Each port gets a placeholder type, which emission keeps.
    pub fn ordered(ports: impl IntoIterator<Item = Spanned<&'src str>>, body: Region) -> Self {
        let ports = ports
            .into_iter()
            .map(|name| {
                let ty = Spanned::new(TypeOutput::placeholder(), name.span);
                Spanned::new(super::BlockArgument { name, ty }, name.span)
            })
            .collect();
        Self {
            name: None,
            ports,
            captures: Vec::new(),
            body,
        }
    }
}

/// An undirected graph body.
///
/// Represents syntax like:
/// ```text
/// ungraph ^ug0(%p0: Type) capture(%theta: f64) {
///   edge %w0 = wire;
///   node_a(%p0, %w0);
///   node_b(%theta, %w0);
/// }
/// ```
///
/// Edge statements are prefixed with the `edge` keyword, which the region's
/// statements record.
#[derive(Debug, Clone, PartialEq)]
pub struct UnGraph<'src, TypeOutput> {
    /// The graph label name (without `^` prefix). `None` in projection mode.
    pub name: Option<Spanned<&'src str>>,
    /// Edge port arguments.
    pub ports: Vec<Spanned<super::BlockArgument<'src, TypeOutput>>>,
    /// Capture arguments.
    pub captures: Vec<Spanned<super::BlockArgument<'src, TypeOutput>>>,
    /// The statements, parsed after the statement that owns them.
    pub body: Region,
}

// --- Shared helpers for graph emit ---

/// Collect port/capture names and types eagerly from parsed block arguments.
pub(crate) fn collect_port_info<'src, TypeOutput, IR>(
    args: &[Spanned<super::BlockArgument<'src, TypeOutput>>],
    ctx: &mut EmitContext<'_, IR>,
) -> Result<(Vec<String>, Vec<IR::Type>), EmitError>
where
    IR: Dialect,
    TypeOutput: EmitIR<IR, Output = IR::Type>,
{
    let mut names = Vec::with_capacity(args.len());
    let mut types = Vec::with_capacity(args.len());
    for arg in args.iter() {
        let ty: IR::Type = arg.value.ty.value.emit(ctx)?;
        types.push(ty);
        names.push(arg.value.name.value.to_string());
    }
    Ok((names, types))
}

/// Reject a parsed graph-body statement the graph builders assert against, so
/// bad input is a parse error rather than a panic: a terminator, a statement
/// with successors, and — for an ungraph, where `is_edge` says whether it was
/// written with `edge` — a role that disagrees with the definition or an edge
/// statement with operands.
pub(crate) fn check_graph_member<IR: Dialect>(
    ctx: &EmitContext<'_, IR>,
    stmt: kirin_ir::Statement,
    graph: &str,
    is_edge: Option<bool>,
) -> Result<(), EmitError> {
    let definition = ctx
        .stage
        .statement_arena()
        .get(stmt)
        .expect("statement should exist")
        .definition();
    let error = |what: &str| {
        Err(EmitError::Custom(format!(
            "{graph} body cannot contain {what}: {definition:?}"
        )))
    };
    if definition.is_terminator() {
        return error("a terminator");
    }
    if definition.successors().next().is_some() {
        return error("a statement with successors");
    }
    match is_edge {
        Some(true) if !definition.is_edge() => error("`edge` on a non-edge statement"),
        Some(false) if definition.is_edge() => error("an edge statement without `edge`"),
        Some(true) if definition.arguments().next().is_some() => {
            error("an edge statement with operands")
        }
        _ => Ok(()),
    }
}

// --- Opening bodies for emission ---

/// Create a graph's ports and captures and bind their names in the current
/// scope. Returns the port values in order.
fn bind_ports<IR: Dialect>(
    ctx: &mut EmitContext<'_, IR>,
    ports: &[SSAValue],
    names: impl IntoIterator<Item = String>,
) -> Result<(), EmitError> {
    for (value, name) in ports.iter().zip(names) {
        ctx.register_ssa(name, *value)?;
    }
    Ok(())
}

impl<'src, TypeOutput> DiGraph<'src, TypeOutput> {
    /// Emit the header with a default label, as for a standalone graph.
    pub fn open<IR>(&self, ctx: &mut EmitContext<'_, IR>) -> Result<OpenBody<IR>, EmitError>
    where
        IR: Dialect + IsEdge,
        TypeOutput: EmitIR<IR, Output = IR::Type>,
    {
        self.open_field(ctx, "projected", GraphScope::Shared)
    }

    /// Emit the header. The Rust field label names the graph unless it
    /// declares a name. A shared graph sees the enclosing names and allows
    /// forward references; an isolated one sees only its ports and the
    /// statements before each use.
    pub fn open_field<IR>(
        &self,
        ctx: &mut EmitContext<'_, IR>,
        field_label: &str,
        scope: GraphScope,
    ) -> Result<OpenBody<IR>, EmitError>
    where
        IR: Dialect + IsEdge,
        TypeOutput: EmitIR<IR, Output = IR::Type>,
    {
        let name = self
            .name
            .map(|n| n.value.to_string())
            .unwrap_or_else(|| field_label.to_owned());
        let (port_names, port_types) = collect_port_info(&self.ports, ctx)?;
        let (cap_names, cap_types) = collect_port_info(&self.captures, ctx)?;
        let mut builder = ctx.stage.digraph().name(name);
        for (name, ty) in port_names.iter().zip(port_types) {
            builder = builder.port(ty).port_name(name.clone());
        }
        for (name, ty) in cap_names.iter().zip(cap_types) {
            builder = builder.capture(ty).capture_name(name.clone());
        }
        let graph = builder.new();
        let info = ctx
            .stage
            .digraph_arena()
            .get(graph)
            .expect("digraph should exist");
        let ports: Vec<SSAValue> = info
            .edge_ports()
            .iter()
            .map(|p| SSAValue::from(*p))
            .collect();
        let captures: Vec<SSAValue> = info
            .capture_ports()
            .iter()
            .map(|p| SSAValue::from(*p))
            .collect();
        match scope {
            GraphScope::Shared => ctx.push_scope(),
            GraphScope::Isolated => ctx.push_isolated_scope(),
        }
        bind_ports(ctx, &ports, port_names)?;
        bind_ports(ctx, &captures, cap_names)?;
        let relaxed = scope == GraphScope::Shared;
        Ok(OpenBody::digraph(
            graph,
            self.body,
            relaxed.then(|| ctx.scope_depth() - 1),
        ))
    }
}

impl<'src, TypeOutput> UnGraph<'src, TypeOutput> {
    /// Emit the header. An undirected graph allows forward references.
    pub fn open<IR>(&self, ctx: &mut EmitContext<'_, IR>) -> Result<OpenBody<IR>, EmitError>
    where
        IR: Dialect + IsEdge,
        TypeOutput: EmitIR<IR, Output = IR::Type>,
    {
        let name = self
            .name
            .map(|n| n.value.to_string())
            .unwrap_or_else(|| "projected".to_string());
        let (port_names, port_types) = collect_port_info(&self.ports, ctx)?;
        let (cap_names, cap_types) = collect_port_info(&self.captures, ctx)?;
        let mut builder = ctx.stage.ungraph().name(name);
        for (name, ty) in port_names.iter().zip(port_types) {
            builder = builder.port(ty).port_name(name.clone());
        }
        for (name, ty) in cap_names.iter().zip(cap_types) {
            builder = builder.capture(ty).capture_name(name.clone());
        }
        let graph = builder.new();
        let info = ctx
            .stage
            .ungraph_arena()
            .get(graph)
            .expect("ungraph should exist");
        let ports: Vec<SSAValue> = info
            .edge_ports()
            .iter()
            .map(|p| SSAValue::from(*p))
            .collect();
        let captures: Vec<SSAValue> = info
            .capture_ports()
            .iter()
            .map(|p| SSAValue::from(*p))
            .collect();
        ctx.push_scope();
        bind_ports(ctx, &ports, port_names)?;
        bind_ports(ctx, &captures, cap_names)?;
        Ok(OpenBody::ungraph(graph, self.body, ctx.scope_depth() - 1))
    }
}
