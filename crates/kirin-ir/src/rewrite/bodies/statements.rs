//! The statements directly in a body.

use crate::arena::GetInfo;
use crate::{Body, Dialect, Rewriter, Statement};

impl<L: Dialect, S: crate::MutationSink> Rewriter<'_, L, S> {
    /// The statements directly in `body`: a block's chain then its
    /// terminator, every block's in order for a CFG, and a graph's members in
    /// member order.
    pub(in crate::rewrite) fn body_statements(&self, body: Body) -> Vec<Statement> {
        match body {
            Body::Block(block) => self.block_statements(block),
            Body::CFG(cfg) => cfg
                .blocks(self.stage)
                .flat_map(|block| self.block_statements(block))
                .collect(),
            Body::DiGraph(graph) => graph
                .expect_info(self.stage)
                .members()
                .map(|(stmt, _)| stmt)
                .collect(),
            Body::UnGraph(graph) => graph
                .expect_info(self.stage)
                .members()
                .map(|(stmt, _)| stmt)
                .collect(),
        }
    }
}
