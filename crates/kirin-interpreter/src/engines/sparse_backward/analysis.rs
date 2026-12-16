use std::hash::Hash;

use kirin_ir::Product;

use crate::LinkTarget;

/// A sparse-backward analysis defines its call-summary identity.
pub trait SparseBackwardAnalysis<V> {
    /// Identity of a summary for one resolved callable.
    type SummaryKey: Clone + Eq + Hash;

    /// Select a stable key from a bounded space. Equal keys must name the
    /// same callable. The solver joins the requested output facts for every
    /// call assigned to that key.
    fn summary_key(&mut self, target: LinkTarget, outputs: &Product<V>) -> Self::SummaryKey;
}
