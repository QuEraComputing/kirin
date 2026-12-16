use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use kirin_ir::{Dialect, GetInfo, GlobalSymbol, Id, InternTable, SSAInfo, StageInfo, Statement};
use prettyless::{Arena, DocAllocator};

use crate::{ArenaDoc, Config, PrettyPrint};

/// A document builder for pretty printing IR.
///
/// `Document` holds a configuration, an arena allocator, a stage reference,
/// and an optional global symbol table. It provides two categories of API:
///
/// - **Arena methods** (via `Deref<Target = Arena>`): `text()`, `nil()`,
///   `line_()`, etc. for building document fragments.
/// - **IR printing methods**: `print_statement()`, `print_block()`,
///   `print_cfg()`, etc. for rendering structured IR nodes.
///
/// For most use cases, prefer [`PrettyPrintExt::render`] or
/// [`PrettyPrintExt::sprint`] which construct and use a `Document` internally.
pub struct Document<'a, L: Dialect> {
    pub(super) config: Config,
    pub(super) arena: Arena<'a>,
    pub(super) stage: &'a StageInfo<L>,
    pub(super) global_symbols: Option<&'a InternTable<String, GlobalSymbol>>,
    /// The name of the enclosing function, if any.
    ///
    /// Uses `Cell` for interior mutability because `print_specialized_function`
    /// and `print_staged_function` receive `&'a self` (shared reference) but
    /// need to set the function name context before delegating to the dialect's
    /// `PrettyPrint` impl.
    pub(super) function_name: Cell<Option<GlobalSymbol>>,
    /// Whether body printers collapse each nested body to a placeholder,
    /// set while [`Document::print_statement_abbreviated`] runs.
    pub(super) abbreviate_bodies: Cell<bool>,
    /// Each statement's document, printed innermost first so that printing
    /// a body only looks up its statements and never recurses.
    pub(super) printed: RefCell<HashMap<Statement, ArenaDoc<'a>>>,
}

impl<'a, L: Dialect> Document<'a, L> {
    /// Create a new document builder with the given configuration and context.
    ///
    /// Global symbol resolution for function names is not available.
    /// Use [`Document::with_global_symbols`] if you need to resolve
    /// [`GlobalSymbol`] names.
    pub fn new(config: Config, stage: &'a StageInfo<L>) -> Self {
        let arena = Arena::new();
        Self {
            config,
            arena,
            stage,
            global_symbols: None,
            function_name: Cell::new(None),
            abbreviate_bodies: Cell::new(false),
            printed: RefCell::default(),
        }
    }

    /// Create a new document builder with global symbol table support.
    ///
    /// The `global_symbols` table is used to resolve [`GlobalSymbol`] names
    /// (e.g., function names) that were interned via [`Program::intern`](kirin_ir::Program::intern).
    pub fn with_global_symbols(
        config: Config,
        stage: &'a StageInfo<L>,
        global_symbols: &'a InternTable<String, GlobalSymbol>,
    ) -> Self {
        let arena = Arena::new();
        Self {
            config,
            arena,
            stage,
            global_symbols: Some(global_symbols),
            function_name: Cell::new(None),
            abbreviate_bodies: Cell::new(false),
            printed: RefCell::default(),
        }
    }

    /// Returns a reference to the global symbol table, if available.
    pub fn global_symbols(&self) -> Option<&'a InternTable<String, GlobalSymbol>> {
        self.global_symbols
    }

    /// Set the enclosing function name for format-string projections.
    ///
    /// When set, dialect `PrettyPrint` impls can call
    /// [`Document::print_function_name`] to render `@name` for the enclosing
    /// function. This is used by `{:name}` projections in generated
    /// format-string pretty printers.
    pub fn set_function_name(&self, name: Option<GlobalSymbol>) {
        self.function_name.set(name);
    }

    /// Returns the enclosing function name, if one has been set.
    pub fn function_name(&self) -> Option<GlobalSymbol> {
        self.function_name.get()
    }

    /// Indent a document by the configured tab spaces.
    pub fn indent(&'a self, doc: ArenaDoc<'a>) -> ArenaDoc<'a> {
        doc.nest(self.config.tab_spaces as isize)
    }

    /// Create an indented block with a leading line break.
    pub fn block_indent(&'a self, doc: ArenaDoc<'a>) -> ArenaDoc<'a> {
        self.indent(self.arena.line_() + doc)
    }

    /// Returns a reference to the configuration.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Returns a reference to the IR context.
    pub fn stage(&self) -> &'a StageInfo<L> {
        self.stage
    }

    /// Build a list of items with a separator.
    pub fn list<I, U: Clone + Into<Cow<'a, str>>>(
        &'a self,
        items: impl Iterator<Item = I>,
        sep: U,
        f: impl Fn(I) -> ArenaDoc<'a>,
    ) -> ArenaDoc<'a> {
        let mut doc = self.nil();
        let mut first = true;
        for item in items {
            if !first {
                doc += self.text(sep.clone());
            }
            doc += f(item);
            first = false;
        }
        doc
    }

    /// Resolve the display name of an SSA value.
    ///
    /// Returns the symbol-table name if one exists, otherwise falls back
    /// to the numeric ID. The returned string is the bare name without
    /// a `%` prefix.
    pub fn ssa_name<V>(&self, value: V) -> String
    where
        V: Copy + GetInfo<L, Info = SSAInfo<L>>,
        Id: From<V>,
    {
        let info = value.expect_info(self.stage);
        if let Some(name_sym) = info.name()
            && let Some(resolved) = self.stage.symbol_table().resolve(name_sym)
        {
            return resolved.clone();
        }
        format!("{}", Id::from(value).raw())
    }

    /// Render a node to a string.
    pub fn render<N>(&'a mut self, node: &N) -> Result<String, std::fmt::Error>
    where
        N: PrettyPrint,
        L: PrettyPrint,
        L::Type: std::fmt::Display,
    {
        let arena_doc = node.pretty_print(self);
        self.render_doc(arena_doc)
    }

    /// Render an already-built document to a string.
    pub(crate) fn render_doc(&self, doc: ArenaDoc<'a>) -> Result<String, std::fmt::Error> {
        let mut buf = String::new();
        doc.render_fmt(self.config.max_width, &mut buf)?;
        Ok(strip_trailing_whitespace(&buf))
    }
}

impl<'a, L: Dialect> std::ops::Deref for Document<'a, L> {
    type Target = Arena<'a>;

    fn deref(&self) -> &Self::Target {
        &self.arena
    }
}

/// Strip trailing whitespace from each line in the string.
pub(super) fn strip_trailing_whitespace(s: &str) -> String {
    if s.is_empty() {
        return "\n".to_string();
    }
    let mut res = String::with_capacity(s.len());
    for line in s.lines() {
        res.push_str(line.trim_end());
        res.push('\n');
    }
    res
}
