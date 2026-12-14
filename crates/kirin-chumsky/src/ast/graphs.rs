use kirin_ir::{Dialect, IsEdge, SSAValue};

use super::Spanned;
use crate::traits::{EmitContext, EmitError, EmitIR};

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

/// A directed graph body.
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
/// Fields are flat to support both full parsing (with graph header) and
/// projection-based parsing (where pieces come from different format positions).
#[derive(Debug, Clone, PartialEq)]
pub struct DiGraph<'src, TypeOutput, StmtOutput> {
    /// The graph label name (without `^` prefix). `None` in projection mode.
    pub name: Option<Spanned<&'src str>>,
    /// Edge port arguments.
    pub ports: Vec<Spanned<super::BlockArgument<'src, TypeOutput>>>,
    /// Capture arguments.
    pub captures: Vec<Spanned<super::BlockArgument<'src, TypeOutput>>>,
    /// The statements (nodes) in the graph.
    pub statements: Vec<Spanned<StmtOutput>>,
    /// The yield values (output edges).
    pub yields: Vec<Spanned<&'src str>>,
}

impl<'src, TypeOutput: kirin_ir::Placeholder, StmtOutput> DiGraph<'src, TypeOutput, StmtOutput> {
    /// An unnamed ordered body for a handwritten parser, with untyped ports.
    /// Each port gets a placeholder type, which emission keeps.
    pub fn ordered(
        ports: impl IntoIterator<Item = Spanned<&'src str>>,
        statements: Vec<Spanned<StmtOutput>>,
        yields: Vec<Spanned<&'src str>>,
    ) -> Self {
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
            statements,
            yields,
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
/// Edge statements are prefixed with `edge` keyword.
/// The parser interleaves edge and node statements — the `is_edge` flag
/// distinguishes them.
///
/// Fields are flat to support both full parsing and projection-based parsing.
#[derive(Debug, Clone, PartialEq)]
pub struct UnGraph<'src, TypeOutput, StmtOutput> {
    /// The graph label name (without `^` prefix). `None` in projection mode.
    pub name: Option<Spanned<&'src str>>,
    /// Edge port arguments.
    pub ports: Vec<Spanned<super::BlockArgument<'src, TypeOutput>>>,
    /// Capture arguments.
    pub captures: Vec<Spanned<super::BlockArgument<'src, TypeOutput>>>,
    /// All statements in the graph body.
    /// Each is tagged with whether it was prefixed with `edge`.
    pub statements: Vec<UnGraphStatement<'src, StmtOutput>>,
}

/// A statement inside an ungraph body, tagged as edge or node.
#[derive(Debug, Clone, PartialEq)]
pub struct UnGraphStatement<'src, StmtOutput> {
    /// Whether this statement was prefixed with the `edge` keyword.
    pub is_edge: bool,
    /// The parsed statement.
    pub stmt: Spanned<StmtOutput>,
    /// Span of the `edge` keyword, if present (for error reporting).
    pub edge_span: Option<chumsky::span::SimpleSpan>,
    _phantom: std::marker::PhantomData<&'src ()>,
}

impl<'src, StmtOutput> UnGraphStatement<'src, StmtOutput> {
    pub fn new(
        is_edge: bool,
        stmt: Spanned<StmtOutput>,
        edge_span: Option<chumsky::span::SimpleSpan>,
    ) -> Self {
        Self {
            is_edge,
            stmt,
            edge_span,
            _phantom: std::marker::PhantomData,
        }
    }
}

// --- Shared helpers for graph emit ---

/// Collect port/capture names and types eagerly from parsed block arguments.
fn collect_port_info<'src, TypeOutput, IR>(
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
fn check_graph_member<IR: Dialect>(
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

// --- EmitIR implementations ---

impl<'src, TypeOutput, StmtOutput> DiGraph<'src, TypeOutput, StmtOutput> {
    pub fn emit_with<IR>(
        &self,
        ctx: &mut EmitContext<'_, IR>,
        emit_statement: &impl for<'ctx> Fn(
            &StmtOutput,
            &mut EmitContext<'ctx, IR>,
        ) -> Result<kirin_ir::Statement, EmitError>,
    ) -> Result<kirin_ir::DiGraph, EmitError>
    where
        IR: Dialect + IsEdge,
        IR::Type: Clone,
        TypeOutput: EmitIR<IR, Output = IR::Type>,
    {
        self.emit_field_with(ctx, emit_statement, "projected", GraphScope::Shared)
    }

    /// Use the Rust field label unless the graph declares an explicit name.
    /// Isolated regions see only their ports and previously emitted locals.
    pub fn emit_field_with<IR>(
        &self,
        ctx: &mut EmitContext<'_, IR>,
        emit_statement: &impl for<'ctx> Fn(
            &StmtOutput,
            &mut EmitContext<'ctx, IR>,
        ) -> Result<kirin_ir::Statement, EmitError>,
        field_label: &str,
        scope: GraphScope,
    ) -> Result<kirin_ir::DiGraph, EmitError>
    where
        IR: Dialect + IsEdge,
        IR::Type: Clone,
        TypeOutput: EmitIR<IR, Output = IR::Type>,
    {
        match scope {
            GraphScope::Shared => self.emit_in_context(ctx, emit_statement, field_label, scope),
            GraphScope::Isolated => self.emit_in_context(
                &mut EmitContext::new(ctx.stage),
                emit_statement,
                field_label,
                scope,
            ),
        }
    }

    fn emit_in_context<IR>(
        &self,
        ctx: &mut EmitContext<'_, IR>,
        emit_statement: &impl for<'ctx> Fn(
            &StmtOutput,
            &mut EmitContext<'ctx, IR>,
        ) -> Result<kirin_ir::Statement, EmitError>,
        field_label: &str,
        scope: GraphScope,
    ) -> Result<kirin_ir::DiGraph, EmitError>
    where
        IR: Dialect + IsEdge,
        IR::Type: Clone,
        TypeOutput: EmitIR<IR, Output = IR::Type>,
    {
        let graph_name = self
            .name
            .map(|n| n.value.to_string())
            .unwrap_or_else(|| field_label.to_owned());

        // Collect all port/capture types eagerly (before borrowing ctx.stage via builder)
        let (port_names, port_types) = collect_port_info(&self.ports, ctx)?;
        let (cap_names, cap_types) = collect_port_info(&self.captures, ctx)?;

        // Use RAII scope guard so the scope is always popped, even on error.
        let mut guard = ctx.scoped();

        // Phase 1: Create the digraph with ports/captures only (no nodes/yields).
        // This produces real port SSAs immediately.
        let mut builder = guard.stage.digraph().name(graph_name);

        for (name, ty) in port_names.iter().zip(port_types.iter()) {
            builder = builder.port(ty.clone()).port_name(name.clone());
        }

        for (name, ty) in cap_names.iter().zip(cap_types.iter()) {
            builder = builder.capture(ty.clone()).capture_name(name.clone());
        }

        let dg = builder.new();

        // Phase 2: Read back real port/capture SSAs and register them in emit context.
        // Collect SSA values first to avoid borrow conflict with guard.
        let dg_info = guard
            .stage
            .digraph_arena()
            .get(dg)
            .expect("digraph should exist");
        let port_ssas: Vec<SSAValue> = dg_info
            .edge_ports()
            .iter()
            .map(|p| SSAValue::from(*p))
            .collect();
        let cap_ssas: Vec<SSAValue> = dg_info
            .capture_ports()
            .iter()
            .map(|p| SSAValue::from(*p))
            .collect();
        for (ssa, name) in port_ssas.into_iter().zip(port_names.iter()) {
            guard.register_ssa(name.clone(), ssa)?;
        }
        for (ssa, name) in cap_ssas.into_iter().zip(cap_names.iter()) {
            guard.register_ssa(name.clone(), ssa)?;
        }

        // Phase 3: Emit statements under the chosen dominance policy.
        // Graph bodies allow forward SSA references — a statement may reference
        // SSAs defined by later statements (e.g. cycles in signal processing graphs).
        // Use RAII guard so relaxed dominance is always restored, even on error.
        let node_stmts = {
            let mut rd_guard = guard.relaxed_dominance_scope();
            rd_guard.set_relaxed_dominance(scope == GraphScope::Shared);
            let mut stmts = Vec::new();
            for stmt_ast in &self.statements {
                let stmt = emit_statement(&stmt_ast.value, &mut rd_guard)?;
                check_graph_member(&rd_guard, stmt, "digraph", None)?;
                stmts.push(stmt);
            }
            stmts
        };

        // Phase 4: Resolve yield references
        let mut yield_ssas = Vec::new();
        for y in &self.yields {
            let ssa = guard
                .lookup_ssa(y.value)
                .ok_or_else(|| EmitError::UndefinedSSA(y.value.to_string()))?;
            yield_ssas.push(ssa);
        }

        // Drop scope guard — inner names are discarded.
        drop(guard);

        // Phase 5: Attach nodes and yields to the already-created digraph.
        ctx.stage
            .attach_nodes_to_digraph(dg, &node_stmts, &yield_ssas);

        Ok(dg)
    }
}

impl<'src, TypeOutput, StmtOutput, IR> EmitIR<IR> for DiGraph<'src, TypeOutput, StmtOutput>
where
    IR: Dialect + IsEdge,
    IR::Type: Clone,
    TypeOutput: EmitIR<IR, Output = IR::Type>,
    StmtOutput: EmitIR<IR, Output = kirin_ir::Statement>,
{
    type Output = kirin_ir::DiGraph;

    fn emit(&self, ctx: &mut EmitContext<'_, IR>) -> Result<Self::Output, EmitError> {
        self.emit_with(ctx, &|stmt, ctx| stmt.emit(ctx))
    }
}

impl<'src, TypeOutput, StmtOutput> UnGraph<'src, TypeOutput, StmtOutput> {
    pub fn emit_with<IR>(
        &self,
        ctx: &mut EmitContext<'_, IR>,
        emit_statement: &impl for<'ctx> Fn(
            &StmtOutput,
            &mut EmitContext<'ctx, IR>,
        ) -> Result<kirin_ir::Statement, EmitError>,
    ) -> Result<kirin_ir::UnGraph, EmitError>
    where
        IR: Dialect + IsEdge,
        IR::Type: Clone,
        TypeOutput: EmitIR<IR, Output = IR::Type>,
    {
        let graph_name = self
            .name
            .map(|n| n.value.to_string())
            .unwrap_or_else(|| "projected".to_string());

        // Collect all port/capture types eagerly
        let (port_names, port_types) = collect_port_info(&self.ports, ctx)?;
        let (cap_names, cap_types) = collect_port_info(&self.captures, ctx)?;

        // Use RAII scope guard so the scope is always popped, even on error.
        let mut guard = ctx.scoped();

        // Phase 1: Create the ungraph with ports/captures only (no edges/nodes).
        let mut builder = guard.stage.ungraph().name(graph_name);

        for (name, ty) in port_names.iter().zip(port_types.iter()) {
            builder = builder.port(ty.clone()).port_name(name.clone());
        }

        for (name, ty) in cap_names.iter().zip(cap_types.iter()) {
            builder = builder.capture(ty.clone()).capture_name(name.clone());
        }

        let ug = builder.new();

        // Phase 2: Read back real port/capture SSAs and register them in emit context.
        // Collect SSA values first to avoid borrow conflict with guard.
        let ug_info = guard
            .stage
            .ungraph_arena()
            .get(ug)
            .expect("ungraph should exist");
        let port_ssas: Vec<SSAValue> = ug_info
            .edge_ports()
            .iter()
            .map(|p| SSAValue::from(*p))
            .collect();
        let cap_ssas: Vec<SSAValue> = ug_info
            .capture_ports()
            .iter()
            .map(|p| SSAValue::from(*p))
            .collect();
        for (ssa, name) in port_ssas.into_iter().zip(port_names.iter()) {
            guard.register_ssa(name.clone(), ssa)?;
        }
        for (ssa, name) in cap_ssas.into_iter().zip(cap_names.iter()) {
            guard.register_ssa(name.clone(), ssa)?;
        }

        // Phase 3: Emit all statements with relaxed dominance, tracking edge vs node.
        // Use RAII guard so relaxed dominance is always restored, even on error.
        let (edge_stmts, node_stmts) = {
            let mut rd_guard = guard.relaxed_dominance_scope();
            let mut edges = Vec::new();
            let mut nodes = Vec::new();
            for ug_stmt in &self.statements {
                let stmt = emit_statement(&ug_stmt.stmt.value, &mut rd_guard)?;
                check_graph_member(&rd_guard, stmt, "ungraph", Some(ug_stmt.is_edge))?;
                if ug_stmt.is_edge {
                    edges.push(stmt);
                } else {
                    nodes.push(stmt);
                }
            }
            (edges, nodes)
        };

        // Drop scope guard — inner names are discarded.
        drop(guard);

        // Phase 4: Attach edges and nodes to the already-created ungraph.
        ctx.stage
            .attach_nodes_to_ungraph(ug, &edge_stmts, &node_stmts);

        Ok(ug)
    }
}

impl<'src, TypeOutput, StmtOutput, IR> EmitIR<IR> for UnGraph<'src, TypeOutput, StmtOutput>
where
    IR: Dialect + IsEdge,
    IR::Type: Clone,
    TypeOutput: EmitIR<IR, Output = IR::Type>,
    StmtOutput: EmitIR<IR, Output = kirin_ir::Statement>,
{
    type Output = kirin_ir::UnGraph;

    fn emit(&self, ctx: &mut EmitContext<'_, IR>) -> Result<Self::Output, EmitError> {
        self.emit_with(ctx, &|stmt, ctx| stmt.emit(ctx))
    }
}
