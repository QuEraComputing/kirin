use kirin_ir::walk::{PostOrder, WalkOrder, WalkResult};
use kirin_ir::{
    Block, CFG, DiGraph, Dialect, GetInfo, GlobalSymbol, GraphMember, Id, Module, Port, SSAInfo,
    SSAValue, Signature, SpecializedFunction, StagedFunction, Statement, Symbol, UnGraph,
};
use kirin_lexer::quote_name;
use prettyless::DocAllocator;

use crate::{ArenaDoc, PrettyPrint};

use super::builder::Document;

// Methods for printing IR nodes that need L: PrettyPrint bound
impl<'a, L: Dialect + PrettyPrint> Document<'a, L>
where
    L::Type: std::fmt::Display,
{
    /// Resolve a block/graph name to `^resolved` or fall back to `fallback`'s Display output.
    ///
    /// Used by `print_untagged_block`, `print_digraph`, and `print_ungraph` to avoid
    /// duplicating the symbol-table lookup + caret-prefix logic.
    pub(crate) fn resolve_caret_name(
        &self,
        name: Option<Symbol>,
        fallback: impl std::fmt::Display,
    ) -> String {
        name.and_then(|name_sym| {
            self.stage
                .symbol_table()
                .resolve(name_sym)
                .map(|s| format!("^{}", quote_name(s)))
        })
        .unwrap_or_else(|| format!("{}", fallback))
    }

    /// Format an SSA value as `%name: Type`.
    ///
    /// Used by block argument printing, port list printing, and projection
    /// helpers to avoid duplicating the `%name: Type` pattern.
    fn format_typed_ssa_binding<V>(&'a self, value: V) -> ArenaDoc<'a>
    where
        V: Copy + GetInfo<L, Info = SSAInfo<L>>,
        Id: From<V>,
    {
        let name = self.ssa_name(value);
        let info = value.expect_info(self.stage);
        self.text(format!("%{}: {}", quote_name(&name), info.ty()))
    }

    /// Print an SSA value reference as `%name`.
    ///
    /// Resolves the name via [`Document::ssa_name`] and prepends `%`.
    pub fn print_ssa_ref<V>(&'a self, value: V) -> ArenaDoc<'a>
    where
        V: Copy + GetInfo<L, Info = SSAInfo<L>>,
        Id: From<V>,
    {
        self.text(format!("%{}", quote_name(&self.ssa_name(value))))
    }

    /// Print the type of an SSA value.
    pub fn print_ssa_type<V>(&'a self, value: V) -> ArenaDoc<'a>
    where
        V: Copy + GetInfo<L, Info = SSAInfo<L>>,
        Id: From<V>,
    {
        let info = value.expect_info(self.stage);
        self.text(format!("{}", info.ty()))
    }

    /// Print a function signature as `(T, T) -> T`.
    ///
    /// Uses a generic type parameter `T: Display` so that the caller can pass
    /// `Signature<T>` where `T` is the struct's type parameter — the `Display`
    /// bound is satisfied because the enclosing `PrettyPrint` method has
    /// `L::Type: Display` and the dialect sets `Type = T`.
    pub fn print_signature<T: std::fmt::Display>(&'a self, sig: &Signature<T>) -> ArenaDoc<'a> {
        self.text(format!("{}", sig))
    }

    /// Print a signature's params as a comma-separated list.
    pub fn print_signature_inputs<T: std::fmt::Display>(
        &'a self,
        sig: &Signature<T>,
    ) -> ArenaDoc<'a> {
        let parts: Vec<String> = sig.params().iter().map(|p| format!("{}", p)).collect();
        self.text(parts.join(", "))
    }

    /// Print a signature's return types.
    pub fn print_signature_return<T: std::fmt::Display>(
        &'a self,
        sig: &Signature<T>,
    ) -> ArenaDoc<'a> {
        self.text(sig.rets_to_string())
    }

    /// Pretty print a statement by printing its definition.
    ///
    /// Prints `%name1, %name2 = ` before the dialect body for statements
    /// that produce results. The dialect's `pretty_print` only handles the
    /// dialect-specific body (keyword, operands, types).
    pub fn print_statement(&'a self, stmt: &Statement) -> ArenaDoc<'a> {
        // Abbreviated bodies print no nested statements, and their documents
        // differ from the full ones, so they bypass the memo.
        if self.abbreviate_bodies.get() {
            return self.print_one_statement(stmt);
        }
        if let Some(doc) = self.printed.borrow().get(stmt) {
            return doc.clone();
        }
        // Visit nested statements before their owners, so each body printer
        // finds its statements already printed. Nesting depth then costs heap,
        // not stack.
        PostOrder::walk(self.stage, *stmt, |_, nested| {
            if !self.printed.borrow().contains_key(&nested) {
                let doc = self.print_one_statement(&nested);
                self.printed.borrow_mut().insert(nested, doc);
            }
            WalkResult::Advance
        });
        self.printed.borrow()[stmt].clone()
    }

    /// Print `stmt` alone; its body printers look up nested statements.
    fn print_one_statement(&'a self, stmt: &Statement) -> ArenaDoc<'a> {
        let stmt_info = stmt.expect_info(self.stage);
        let def = stmt_info.definition();

        let results: Vec<_> = stmt.results::<L>(self.stage).collect();
        if results.is_empty() {
            def.pretty_print(self)
        } else {
            let mut result_doc = self.nil();
            for (i, rv) in results.iter().enumerate() {
                if i > 0 {
                    result_doc += self.text(", ");
                }
                result_doc += self.print_ssa_ref(**rv);
            }
            result_doc + self.text(" = ") + def.pretty_print(self)
        }
    }

    /// Pretty print a statement as [`Document::print_statement`] does, but
    /// with each nested body collapsed: a `Block`, `CFG`, `DiGraph` or
    /// `UnGraph` field prints as `{...}`, and a `{field:body}` projection as
    /// `...`. Ports, captures and block arguments still print.
    ///
    /// This names a statement in one line, such as `if %c then {...} else
    /// {...}`. The output is for reading only and does not parse back.
    pub fn print_statement_abbreviated(&'a self, stmt: &Statement) -> ArenaDoc<'a> {
        let outer = self.abbreviate_bodies.replace(true);
        let doc = self.print_statement(stmt);
        self.abbreviate_bodies.set(outer);
        doc
    }

    /// While [`Document::print_statement_abbreviated`] runs, `placeholder`
    /// for a body printer to print instead of the body.
    pub(super) fn abbreviated_body(&'a self, placeholder: &'static str) -> Option<ArenaDoc<'a>> {
        self.abbreviate_bodies.get().then(|| self.text(placeholder))
    }

    /// Pretty print a standalone `Block` body, tagged with its `block` discriminator.
    ///
    /// Renders as:
    /// ```text
    /// block ^name(%arg0: type) {
    ///   <statements>
    /// }
    /// ```
    ///
    /// This is the printer behind the default `{body}` interpolation of a
    /// `Block` field, and is the exact inverse of `kirin_chumsky::block`.
    /// A CFG's member blocks are *not* printed through here — they stay
    /// untagged; the shared untagged block-rendering helper handles those.
    pub fn print_block(&'a self, block: &Block) -> ArenaDoc<'a> {
        if let Some(elided) = self.abbreviated_body("{...}") {
            return elided;
        }
        self.text("block ") + self.print_untagged_block(block)
    }

    /// Pretty print a block with its header and statements, **without** the
    /// `block` discriminator keyword.
    ///
    /// Renders as `^name(%arg0: type) { <statements> }`.
    ///
    /// Internal: this is the shared block-rendering helper. [`Document::print_block`]
    /// wraps it with the `block` keyword; [`Document::print_cfg`] and
    /// [`Document::print_cfg_body_only`] use it directly, because the enclosing
    /// `cfg { ... }` already names the body kind for every member block.
    pub(crate) fn print_untagged_block(&'a self, block: &Block) -> ArenaDoc<'a> {
        let block_info = block.expect_info(self.stage);

        // Build block header with arguments: ^name(%arg0: type, %arg1: type)
        let block_name = self.resolve_caret_name(block_info.name(), block);
        let mut header = self.text(block_name);

        // Add arguments
        let args = block_info.arguments();
        if !args.is_empty() {
            let args_doc = self.list(args.iter(), ", ", |arg| self.format_typed_ssa_binding(*arg));
            header += args_doc.enclose("(", ")");
        }

        // Build block body with statements
        let mut inner = self.nil();
        for (i, stmt) in block.statements(self.stage).enumerate() {
            if i > 0 {
                inner += self.line_();
            }
            inner += self.print_statement(&stmt) + self.text(";");
        }
        if let Some(terminator) = block.terminator(self.stage) {
            if !inner.is_nil() {
                inner += self.line_();
            }
            inner += self.print_statement(&terminator) + self.text(";");
        }

        header + self.text(" {") + self.block_indent(inner) + self.line_() + self.text("}")
    }

    /// Pretty print a CFG body, tagged with its `cfg` discriminator.
    ///
    /// Renders as:
    /// ```text
    /// cfg {
    ///   ^entry(%arg0: type) {
    ///     <statements>
    ///   }
    /// }
    /// ```
    ///
    /// This is the printer behind the default `{body}` interpolation of a `CFG`
    /// field, and is the exact inverse of `kirin_chumsky::cfg`. Member blocks
    /// are rendered untagged — `cfg` names the body kind once for the whole
    /// container.
    pub fn print_cfg(&'a self, cfg: &CFG) -> ArenaDoc<'a> {
        if let Some(elided) = self.abbreviated_body("{...}") {
            return elided;
        }
        self.text("cfg ") + self.print_callable_cfg(cfg)
    }

    /// Print a callable CFG with braces and no body-kind keyword.
    pub fn print_callable_cfg(&'a self, cfg: &CFG) -> ArenaDoc<'a> {
        if let Some(elided) = self.abbreviated_body("{...}") {
            return elided;
        }
        self.block_indent(self.print_cfg_body_only(cfg))
            .enclose("{", "}")
    }

    /// Enclose a tagged graph or block in the callable's outer braces.
    pub fn print_callable_body(&'a self, body: ArenaDoc<'a>) -> ArenaDoc<'a> {
        if let Some(elided) = self.abbreviated_body("{...}") {
            return elided;
        }
        self.text("{") + self.block_indent(body) + self.line_() + self.text("}")
    }

    /// Pretty print a list of ports.
    ///
    /// Edge ports (`ports[..edge_count]`) are printed as `(%name: Type, ...)`.
    /// If capture ports (`ports[edge_count..]`) are present, they are appended as
    /// ` capture(%name: Type, ...)`.
    pub fn print_ports(&'a self, ports: &[Port], edge_count: usize) -> ArenaDoc<'a> {
        let edge_ports = &ports[..edge_count];
        let capture_ports = &ports[edge_count..];

        if edge_ports.is_empty() && capture_ports.is_empty() {
            return self.nil();
        }

        let edge_doc = self.print_port_list(edge_ports).enclose("(", ")");

        if capture_ports.is_empty() {
            edge_doc
        } else {
            let capture_doc = self.print_port_list(capture_ports).enclose("(", ")");
            if edge_ports.is_empty() {
                self.text("()") + self.text(" capture") + capture_doc
            } else {
                edge_doc + self.text(" capture") + capture_doc
            }
        }
    }

    /// Pretty print a directed graph body.
    pub fn print_digraph(&'a self, digraph: &DiGraph) -> ArenaDoc<'a> {
        if let Some(elided) = self.abbreviated_body("{...}") {
            return elided;
        }
        let info = digraph.expect_info(self.stage);

        // Header: digraph ^name(ports) {
        let graph_name = self.resolve_caret_name(info.name(), digraph);

        let mut header = self.text("digraph ") + self.text(graph_name);
        header += self.print_ports(info.ports(), info.edge_count());

        let inner = self.print_digraph_body_only(digraph);
        header + self.text(" {") + self.block_indent(inner) + self.line_() + self.text("}")
    }

    /// Pretty print an undirected graph body.
    pub fn print_ungraph(&'a self, ungraph: &UnGraph) -> ArenaDoc<'a> {
        if let Some(elided) = self.abbreviated_body("{...}") {
            return elided;
        }
        let info = ungraph.expect_info(self.stage);

        // Header: ungraph ^name(ports) {
        let graph_name = self.resolve_caret_name(info.name(), ungraph);

        let mut header = self.text("ungraph ") + self.text(graph_name);
        header += self.print_ports(info.ports(), info.edge_count());

        let inner = self.print_ungraph_body_only(ungraph);
        header + self.text(" {") + self.block_indent(inner) + self.line_() + self.text("}")
    }

    /// Pretty print a specialized function with its full header.
    ///
    /// The framework contributes only the `specialize @stage` prefix; everything
    /// after it is the dialect's own format string. With the common
    /// `"fn {:name}{sig} {body}"` over a `CFG` field that renders as:
    /// ```text
    /// specialize @stage fn @name(Type0, Type1) -> RetType cfg {
    ///   ^entry(%arg0: Type0, %arg1: Type1) {
    ///     <statements>
    ///   }
    /// }
    /// ```
    ///
    /// Sets the enclosing function name on the document so that dialect
    /// `PrettyPrint` impls can access it via [`Document::print_function_name`].
    pub fn print_specialized_function(&'a self, func: &SpecializedFunction) -> ArenaDoc<'a> {
        let (staged_fn, idx) = func.id();
        let staged_info = staged_fn.expect_info(self.stage);
        let spec = &staged_info.specializations()[idx];

        // Set function context so the definition's PrettyPrint can access it
        // via doc.print_function_name() and doc.print_return_types().
        let prev_name = self.function_name();
        self.set_function_name(staged_info.name());

        let header = self.text("specialize @") + self.text(self.stage_symbol_text());

        let definition = self.print_statement(spec.definition());
        self.set_function_name(prev_name);

        header + self.text(" ") + definition
    }

    /// Pretty print a staged function with all its non-invalidated specializations.
    ///
    /// The staged signature is rendered as a declaration:
    /// ```text
    /// stage @A fn @name(Type0, Type1) -> RetType;
    /// ```
    ///
    /// Each active specialization is then rendered as (body layout is
    /// dialect-controlled; `cfg { ... }` is what a `CFG` field's `{body}` gives):
    /// ```text
    /// specialize @A fn @name(Type0, Type1) -> RetType cfg { ... }
    /// ```
    pub fn print_staged_function(&'a self, func: &StagedFunction) -> ArenaDoc<'a> {
        self.print_staged_function_where(func, |_| true)
    }

    pub(crate) fn print_staged_function_where(
        &'a self,
        func: &StagedFunction,
        include: impl Fn(&Statement) -> bool,
    ) -> ArenaDoc<'a> {
        let info = func.expect_info(self.stage);
        let active: Vec<_> = info
            .specializations()
            .iter()
            .filter(|s| !s.is_invalidated() && include(s.definition()))
            .collect();

        let mut doc = self.print_stage_header(info.name(), info.signature());
        if active.is_empty() {
            return doc;
        }

        // Set function context for definition PrettyPrint projections.
        let prev_name = self.function_name();
        self.set_function_name(info.name());

        for spec in active {
            doc += self.line_();
            doc += self.text("specialize @") + self.text(self.stage_symbol_text());
            doc += self.text(" ") + self.print_statement(spec.definition());
        }

        self.set_function_name(prev_name);
        doc
    }

    /// Print a standalone function header line: `fn @name(T0, T1) -> Ret`
    ///
    /// Uses the given signature for parameter types and return type.
    pub fn print_function_header(
        &'a self,
        name: Option<GlobalSymbol>,
        sig: &Signature<L::Type>,
    ) -> ArenaDoc<'a> {
        self.text("fn @") + self.print_fn_signature(name, sig)
    }

    /// Print a module as written in program text: `stage @A mod @name { ... }`.
    pub fn print_stage_module(&'a self, module: &Module) -> ArenaDoc<'a> {
        self.print_stage_module_with_bindings(module, &Default::default())
    }

    fn print_stage_header(
        &'a self,
        name: Option<GlobalSymbol>,
        sig: &Signature<L::Type>,
    ) -> ArenaDoc<'a> {
        self.text("stage @")
            + self.text(self.stage_symbol_text())
            + self.text(" fn @")
            + self.print_fn_signature(name, sig)
            + self.text(";")
    }

    /// Render `name(T0, T1) -> R0, R1` — shared by all header variants. A
    /// signature with no returns renders `name(T0, T1)`.
    fn print_fn_signature(
        &'a self,
        name: Option<GlobalSymbol>,
        sig: &Signature<L::Type>,
    ) -> ArenaDoc<'a> {
        let params = self.list(sig.params().iter(), ", ", |p| self.text(format!("{}", p)));
        let header = self.text(self.function_symbol_text(name)) + params.enclose("(", ")");
        if sig.rets().is_empty() {
            header
        } else {
            header + self.text(" -> ") + self.text(sig.rets_to_string())
        }
    }

    fn function_symbol_text(&self, name: Option<GlobalSymbol>) -> String {
        name.map(|symbol| self.resolve_global_symbol(symbol))
            .unwrap_or_else(|| "unnamed".to_string())
    }

    pub(super) fn stage_symbol_text(&self) -> String {
        if let Some(name) = self.stage.name() {
            return self.resolve_global_symbol(name);
        }
        if let Some(id) = self.stage.stage_id() {
            return Id::from(id).raw().to_string();
        }
        "0".to_string()
    }

    fn resolve_global_symbol(&self, symbol: GlobalSymbol) -> String {
        self.global_symbols
            .and_then(|symbols| symbols.resolve(symbol))
            .map(|name| quote_name(name).into_owned())
            .unwrap_or_else(|| usize::from(symbol).to_string())
    }

    // ── Function context helpers ────────────────────────────────────────────────

    /// Print the enclosing function name as `@symbol_name`.
    ///
    /// Used by `{:name}` projection in generated PrettyPrint code.
    /// Returns `@unnamed` if no function name has been set via
    /// [`Document::set_function_name`].
    pub fn print_function_name(&'a self) -> ArenaDoc<'a> {
        let name_text = self
            .function_name()
            .map(|symbol| self.resolve_global_symbol(symbol))
            .unwrap_or_else(|| "unnamed".to_string());
        self.text(format!("@{}", name_text))
    }

    // ── Projection helpers (for format-string projections like {body:ports}) ──

    /// Print only the edge port declarations: `%name: Type, %name: Type`
    ///
    /// No parentheses — the caller adds those via literal tokens in the format string.
    pub fn print_ports_only(&'a self, ports: &[Port], edge_count: usize) -> ArenaDoc<'a> {
        let edge_ports = &ports[..edge_count];
        self.print_port_list(edge_ports)
    }

    /// Print only the capture port declarations: `%name: Type, %name: Type`
    ///
    /// No parentheses or `capture` keyword — the caller adds those via literal tokens.
    pub fn print_captures_only(&'a self, ports: &[Port], edge_count: usize) -> ArenaDoc<'a> {
        let capture_ports = &ports[edge_count..];
        self.print_port_list(capture_ports)
    }

    /// Print only yield types: `Type, Type`
    ///
    /// Prints the *type* of each yield value, comma-separated.
    pub fn print_yields_only(&'a self, yields: &[SSAValue]) -> ArenaDoc<'a> {
        self.list(yields.iter(), ", ", |ssa| self.print_ssa_type(*ssa))
    }

    /// Print a DiGraph body only: statements in dependency order + yield, no header,
    /// no braces.
    pub fn print_digraph_body_only(&'a self, digraph: &DiGraph) -> ArenaDoc<'a> {
        if let Some(elided) = self.abbreviated_body("...") {
            return elided;
        }
        let info = digraph.expect_info(self.stage);

        // Definitions before uses, so a graph that allows no forward
        // references reparses. Member order is kept where it already is.
        let mut inner = self.nil();
        let mut first = true;
        for stmt in self.dependency_order(digraph) {
            if !first {
                inner += self.line_();
            }
            inner += self.print_statement(&stmt) + self.text(";");
            first = false;
        }

        if !info.yields().is_empty() {
            if !first {
                inner += self.line_();
            }
            let yield_doc = self.list(info.yields().iter(), ", ", |ssa| self.print_ssa_ref(*ssa));
            inner += self.text("yield ") + yield_doc + self.text(";");
        }

        inner
    }

    /// Print an UnGraph body only: edge and node statements interleaved in id
    /// order, no header, no braces.
    pub fn print_ungraph_body_only(&'a self, ungraph: &UnGraph) -> ArenaDoc<'a> {
        if let Some(elided) = self.abbreviated_body("...") {
            return elided;
        }
        let info = ungraph.expect_info(self.stage);

        let mut inner = self.nil();
        let mut first = true;
        for (stmt, member) in info.members() {
            if !first {
                inner += self.line_();
            }
            let keyword = match member {
                GraphMember::Edge => self.text("edge "),
                GraphMember::Node(_) => self.nil(),
            };
            inner += keyword + self.print_statement(&stmt) + self.text(";");
            first = false;
        }

        inner
    }

    /// Print a CFG body only: untagged blocks, without the `cfg` keyword or
    /// outer braces.
    ///
    /// Stays raw for `{field:body}` projections — no `cfg` keyword is injected,
    /// and the member blocks are untagged, matching `kirin_chumsky::cfg_body`.
    pub fn print_cfg_body_only(&'a self, cfg: &CFG) -> ArenaDoc<'a> {
        if let Some(elided) = self.abbreviated_body("...") {
            return elided;
        }
        let mut inner = self.nil();
        for block in cfg.blocks(self.stage) {
            inner += self.print_untagged_block(&block);
            inner += self.line_();
        }
        inner
    }

    /// Print a Block body only: statements without the `block` keyword, the
    /// header, or the braces.
    pub fn print_block_body_only(&'a self, block: &Block) -> ArenaDoc<'a> {
        if let Some(elided) = self.abbreviated_body("...") {
            return elided;
        }
        let mut inner = self.nil();
        for (i, stmt) in block.statements(self.stage).enumerate() {
            if i > 0 {
                inner += self.line_();
            }
            inner += self.print_statement(&stmt) + self.text(";");
        }
        if let Some(terminator) = block.terminator(self.stage) {
            if !inner.is_nil() {
                inner += self.line_();
            }
            inner += self.print_statement(&terminator) + self.text(";");
        }
        inner
    }

    /// Print Block arguments only: `%name: Type, %name: Type`
    ///
    /// No parentheses — the caller adds those via literal tokens.
    pub fn print_block_args_only(&'a self, block: &Block) -> ArenaDoc<'a> {
        let block_info = block.expect_info(self.stage);
        let args = block_info.arguments();
        self.list(args.iter(), ", ", |arg| self.format_typed_ssa_binding(*arg))
    }

    /// Helper: print a comma-separated list of ports as `%name: Type, %name: Type`.
    fn print_port_list(&'a self, ports: &[Port]) -> ArenaDoc<'a> {
        self.list(ports.iter(), ", ", |port| {
            self.format_typed_ssa_binding(*port)
        })
    }
}
