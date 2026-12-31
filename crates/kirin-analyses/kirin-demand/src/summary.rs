//! Bounded call-summary identity for strong liveness.

use kirin_interpreter::{LinkTarget, SparseBackwardAnalysis, SummaryBudget};
use kirin_ir::Product;

use crate::Demand;

/// Identifies a reached demand summary.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DemandSummaryKey {
    target: LinkTarget,
    /// None denotes the shared summary for requests beyond the budget.
    outputs: Option<Product<Demand>>,
}

impl DemandSummaryKey {
    /// The key of `target`'s summary for exactly the request `outputs`.
    pub(crate) fn exact(target: LinkTarget, outputs: Product<Demand>) -> Self {
        Self {
            target,
            outputs: Some(outputs),
        }
    }

    /// The resolved callable analyzed by this summary.
    pub fn target(&self) -> LinkTarget {
        self.target
    }

    /// The output demand this summary answers, or `None` for the shared
    /// summary of requests beyond the budget.
    pub fn outputs(&self) -> Option<&Product<Demand>> {
        self.outputs.as_ref()
    }
}

/// Strong liveness's analysis definition for the sparse-backward solver.
#[derive(Default)]
pub struct OutputDemandAnalysis {
    budget: SummaryBudget<Product<Demand>>,
}

impl OutputDemandAnalysis {
    /// Set the number of dedicated summaries per resolved callable.
    pub fn with_budget(limit: usize) -> Self {
        Self {
            budget: SummaryBudget::with_budget(limit),
        }
    }
}

impl SparseBackwardAnalysis<Demand> for OutputDemandAnalysis {
    type SummaryKey = DemandSummaryKey;

    fn summary_key(&mut self, target: LinkTarget, outputs: &Product<Demand>) -> Self::SummaryKey {
        DemandSummaryKey {
            target,
            outputs: self.budget.admit(target, outputs),
        }
    }
}
