use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::LinkTarget;

const DEFAULT_LIMIT: usize = 64;

/// Admits call-summary requests per resolved callable, up to 64 each by default.
///
/// An analysis keeps one budget for its whole run. A request that a callable
/// has admitted stays admitted. A new request is admitted while the callable
/// has room in its budget; after that, the call belongs in the callable's shared
/// summary. The bound keeps the summary space finite, so a recursion whose
/// requests keep changing still converges.
#[derive(Clone, Debug)]
pub struct SummaryBudget<T> {
    limit: usize,
    admitted: HashMap<LinkTarget, HashSet<T>>,
}

impl<T> Default for SummaryBudget<T> {
    fn default() -> Self {
        Self::with_budget(DEFAULT_LIMIT)
    }
}

impl<T> SummaryBudget<T> {
    /// Start with room for `limit` distinct requests per resolved callable.
    /// A limit of zero sends every request to the callable's shared summary.
    pub fn with_budget(limit: usize) -> Self {
        Self {
            limit,
            admitted: HashMap::new(),
        }
    }
}

impl<T: Clone + Eq + Hash> SummaryBudget<T> {
    /// Admit `request` for `target`. Returns the request when it has its own
    /// summary, or `None` when the target's budget is spent and the call
    /// belongs in the shared summary.
    pub fn admit(&mut self, target: LinkTarget, request: &T) -> Option<T> {
        let admitted = self.admitted.entry(target).or_default();
        if admitted.contains(request) {
            Some(request.clone())
        } else if admitted.len() < self.limit {
            admitted.insert(request.clone());
            Some(request.clone())
        } else {
            None
        }
    }
}
