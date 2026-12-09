//! Bounded call-summary identity for strong liveness.

use std::collections::{HashMap, HashSet};

use kirin_interpreter::{LinkTarget, SparseBackwardAnalysis};
use kirin_ir::Product;

use crate::Demand;

const MAX_SUMMARIES_PER_TARGET: usize = 64;

/// Identifies a reached demand summary.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DemandSummaryKey {
    target: LinkTarget,
    /// None denotes the shared summary for requests beyond the budget.
    outputs: Option<Product<Demand>>,
}

#[derive(Default)]
pub struct OutputDemandAnalysis {
    admitted: HashMap<LinkTarget, HashSet<Product<Demand>>>,
}

impl SparseBackwardAnalysis<Demand> for OutputDemandAnalysis {
    type SummaryKey = DemandSummaryKey;

    fn summary_key(&mut self, target: LinkTarget, outputs: &Product<Demand>) -> Self::SummaryKey {
        let admitted = self.admitted.entry(target).or_default();
        let outputs = if let Some(request) = admitted.get(outputs) {
            Some(request.clone())
        } else if admitted.len() < MAX_SUMMARIES_PER_TARGET {
            admitted.insert(outputs.clone());
            Some(outputs.clone())
        } else {
            None
        };
        DemandSummaryKey { target, outputs }
    }
}
