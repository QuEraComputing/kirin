//! Bounded call-summary identity for constant propagation.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use kirin_interpreter::{
    InterpreterError, JoinThenWiden, LinkTarget, SparseForwardAnalysis, WideningStrategy,
};
use kirin_ir::Product;

use crate::ConstPropValue;

const MAX_SUMMARIES_PER_TARGET: usize = 64;

/// Identifies a reached constant-propagation summary.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ConstPropSummaryKey<C> {
    target: LinkTarget,
    /// None denotes the shared summary for tuples beyond the budget.
    arguments: Option<Vec<ConstPropValue<C>>>,
}

impl<C> ConstPropSummaryKey<C> {
    /// The resolved callable analyzed by this summary.
    pub fn target(&self) -> LinkTarget {
        self.target
    }
}

type Arguments<C> = Vec<ConstPropValue<C>>;

/// Constant propagation's analysis definition for the sparse-forward solver.
pub struct ConstPropAnalysis<C> {
    admitted: HashMap<LinkTarget, HashSet<Arguments<C>>>,
    widening: JoinThenWiden,
}

impl<C> Default for ConstPropAnalysis<C> {
    fn default() -> Self {
        Self {
            admitted: HashMap::new(),
            widening: JoinThenWiden::default(),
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
        let admitted = self.admitted.entry(target).or_default();
        let arguments = if let Some(tuple) = admitted.get(args.as_slice()) {
            Some(tuple.clone())
        } else if admitted.len() < MAX_SUMMARIES_PER_TARGET {
            let tuple = args.as_slice().to_vec();
            admitted.insert(tuple.clone());
            Some(tuple)
        } else {
            None
        };
        ConstPropSummaryKey { target, arguments }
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
