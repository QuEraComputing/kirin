use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use super::builder::Document;
use crate::{ArenaDoc, PrettyPrint};
use kirin_ir::{DiGraph, Dialect, GetInfo, Statement, Use};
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

    /// The nodes of `body`, each after the nodes whose results it reads,
    /// including reads from its nested bodies. Otherwise member order is
    /// kept. Rewrites append new nodes, so member order alone can place a
    /// replacement producer after its consumers. Nodes on a cycle, which
    /// only a graph with forward references can have, keep member order.
    pub(super) fn dependency_order(&self, body: &DiGraph) -> Vec<Statement> {
        let stage = self.stage();
        let nodes: Vec<Statement> = body.expect_info(stage).nodes().collect();
        let position: HashMap<Statement, usize> =
            nodes.iter().enumerate().map(|(i, &s)| (s, i)).collect();
        let mut consumers = vec![Vec::new(); nodes.len()];
        let mut pending = vec![0usize; nodes.len()];
        for (producer, node) in nodes.iter().enumerate() {
            for &result in node.results(stage) {
                let Some(info) = result.get_info(stage) else {
                    continue;
                };
                for &value_use in info.uses() {
                    // A nested graph's yield reads the value for the
                    // statement that owns the graph.
                    let mut reader = match value_use {
                        Use::StatementOperand { stmt, .. } => Some(stmt),
                        Use::DiGraphYield { graph, .. } => {
                            graph.get_info(stage).and_then(|info| info.parent())
                        }
                    };
                    // Climb from a nested reader to its node in this body.
                    while let Some(current) = reader {
                        if let Some(&consumer) = position.get(&current) {
                            if consumer != producer {
                                consumers[producer].push(consumer);
                                pending[consumer] += 1;
                            }
                            break;
                        }
                        reader = current.owner(stage);
                    }
                }
            }
        }
        let mut ready: BinaryHeap<_> = (0..nodes.len())
            .filter(|&i| pending[i] == 0)
            .map(Reverse)
            .collect();
        let mut placed = vec![false; nodes.len()];
        let mut order = Vec::with_capacity(nodes.len());
        while let Some(Reverse(i)) = ready.pop() {
            placed[i] = true;
            order.push(nodes[i]);
            for &consumer in &consumers[i] {
                pending[consumer] -= 1;
                if pending[consumer] == 0 {
                    ready.push(Reverse(consumer));
                }
            }
        }
        order.extend(
            nodes
                .iter()
                .zip(&placed)
                .filter(|(_, placed)| !**placed)
                .map(|(&node, _)| node),
        );
        order
    }
}

impl<'a, L: Dialect + PrettyPrint> Document<'a, L>
where
    L::Type: std::fmt::Display,
{
    /// Wrap the lines of an ordered body in braces, one indented line each.
    /// [`Document::print_statement_abbreviated`] collapses it to `{...}`.
    pub fn print_ordered_block(&'a self, lines: ArenaDoc<'a>) -> ArenaDoc<'a> {
        if let Some(elided) = self.abbreviated_body("{...}") {
            return elided;
        }
        self.text("{") + self.indent(self.hardline() + lines) + self.hardline() + self.text("}")
    }

    /// Emit one statement per line before a dialect-defined exit, each
    /// after the statements it reads, so the text reparses in order.
    pub fn print_ordered_statements(&'a self, body: &DiGraph) -> ArenaDoc<'a> {
        // An abbreviated body prints nothing nested, at any depth.
        if self.abbreviate_bodies.get() {
            return self.nil();
        }
        let mut lines = self.nil();
        for node in self.dependency_order(body) {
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
