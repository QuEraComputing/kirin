use std::hash::Hash;

use kirin_ir::{Product, Widen};

use crate::{InterpreterError, LinkTarget};

/// A sparse-forward analysis defines its call-summary identity.
pub trait SparseForwardAnalysis<V> {
    /// Identity of a summary for one resolved callable.
    type SummaryKey: Clone + Eq + Hash;

    /// Select a stable key from a bounded space. Equal keys must name the
    /// same callable. The solver merges the original arguments for every call
    /// assigned to that key.
    fn summary_key(&mut self, target: LinkTarget, args: &Product<V>) -> Self::SummaryKey;
}

/// Explore/join strategy: combines an `incoming` abstract state into the
/// `current` state at a merge point, deciding join vs. widening from `visits`.
pub trait WideningStrategy<V> {
    fn merge(
        &self,
        current: &Product<V>,
        incoming: &Product<V>,
        visits: usize,
    ) -> Result<Product<V>, InterpreterError>;
}

/// Join entries through `widen_after` merges, then widen on later visits.
#[derive(Clone, Copy, Debug)]
pub struct JoinThenWiden {
    pub widen_after: usize,
}

impl Default for JoinThenWiden {
    fn default() -> Self {
        Self { widen_after: 3 }
    }
}

impl<V> WideningStrategy<V> for JoinThenWiden
where
    V: Clone + Widen,
{
    fn merge(
        &self,
        current: &Product<V>,
        incoming: &Product<V>,
        visits: usize,
    ) -> Result<Product<V>, InterpreterError> {
        join_products(current, incoming, visits > self.widen_after)
    }
}

/// Element-wise join (or widen) of two products of equal arity.
fn join_products<V>(
    old: &Product<V>,
    new: &Product<V>,
    widen: bool,
) -> Result<Product<V>, InterpreterError>
where
    V: Clone + Widen,
{
    if old.len() != new.len() {
        return Err(InterpreterError::ProductArityMismatch {
            expected: old.len(),
            actual: new.len(),
        });
    }
    Ok(old
        .iter()
        .zip(new.iter())
        .map(|(old, new)| if widen { old.widen(new) } else { old.join(new) })
        .collect())
}
