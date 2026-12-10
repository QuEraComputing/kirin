//! Bounded call-summary identity for constant propagation.

use std::hash::Hash;

use kirin_interpreter::{
    InterpreterError, JoinThenWiden, LinkTarget, SparseForwardAnalysis, SummaryBudget,
    WideningStrategy,
};
use kirin_ir::Product;

use crate::ConstPropValue;

/// Identifies a reached constant-propagation summary.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ConstPropSummaryKey<C> {
    target: LinkTarget,
    /// None denotes the shared summary for tuples beyond the budget.
    arguments: Option<Product<ConstPropValue<C>>>,
}

impl<C> ConstPropSummaryKey<C> {
    /// The resolved callable analyzed by this summary.
    pub fn target(&self) -> LinkTarget {
        self.target
    }

    /// The argument facts this summary was entered with, or `None` for the
    /// shared summary of tuples beyond the budget.
    pub fn arguments(&self) -> Option<&[ConstPropValue<C>]> {
        self.arguments.as_ref().map(Product::as_slice)
    }
}

/// Constant propagation's analysis definition for the sparse-forward solver.
pub struct ConstPropAnalysis<C> {
    budget: SummaryBudget<Product<ConstPropValue<C>>>,
    widening: JoinThenWiden,
}

impl<C> Default for ConstPropAnalysis<C> {
    fn default() -> Self {
        Self {
            budget: SummaryBudget::default(),
            widening: JoinThenWiden::default(),
        }
    }
}

impl<C> ConstPropAnalysis<C> {
    /// Set the number of dedicated summaries per resolved callable.
    pub fn with_budget(limit: usize) -> Self {
        Self {
            budget: SummaryBudget::with_budget(limit),
            ..Self::default()
        }
    }
}

impl<C: Clone + Eq + Hash> SparseForwardAnalysis<ConstPropValue<C>> for ConstPropAnalysis<C> {
    type SummaryKey = ConstPropSummaryKey<C>;

    fn summary_key(
        &mut self,
        target: LinkTarget,
        args: &Product<ConstPropValue<C>>,
    ) -> Self::SummaryKey {
        ConstPropSummaryKey {
            target,
            arguments: self.budget.admit(target, args),
        }
    }
}

impl<C: Clone + PartialEq> WideningStrategy<ConstPropValue<C>> for ConstPropAnalysis<C> {
    fn merge(
        &self,
        current: &Product<ConstPropValue<C>>,
        incoming: &Product<ConstPropValue<C>>,
        visits: usize,
    ) -> Result<Product<ConstPropValue<C>>, InterpreterError> {
        self.widening.merge(current, incoming, visits)
    }
}
