use super::builder::Document;
use crate::{ArenaDoc, PrettyPrint};
use kirin_ir::{DiGraph, Dialect, GetInfo};
use prettyless::DocAllocator;

impl<'a, L: Dialect> Document<'a, L> {
    /// Print a statement keyword including any enclosing wrapper namespace.
    pub fn print_keyword(&'a self, namespace: &[&str], keyword: &'static str) -> ArenaDoc<'a> {
        if namespace.is_empty() {
            self.text(keyword)
        } else {
            self.text(format!("{}.{keyword}", namespace.join(".")))
        }
    }
}

impl<'a, L: Dialect + PrettyPrint> Document<'a, L>
where
    L::Type: std::fmt::Display,
{
    /// Emit one statement per line before a dialect-defined exit.
    pub fn print_ordered_statements(&'a self, body: &DiGraph) -> ArenaDoc<'a> {
        let mut lines = self.nil();
        for node in body.expect_info(self.stage()).nodes() {
            lines += self.print_statement(&node) + self.hardline();
        }
        lines
    }

    /// Add the separator after an exit keyword only for nonempty yields.
    pub fn print_yield_names(&'a self, body: &DiGraph) -> ArenaDoc<'a> {
        let values = body.expect_info(self.stage()).yields();
        if values.is_empty() {
            self.nil()
        } else {
            self.space() + self.list(values.iter(), ", ", |v| self.print_ssa_ref(*v))
        }
    }
}
