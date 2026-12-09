use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::LinkTarget;

/// The number of distinct requests each callable can admit.
const PER_TARGET: usize = 64;

/// Admits call-summary requests per resolved callable, up to 64 each.
///
/// An analysis keeps one budget for its whole run. A request that a callable
/// has admitted stays admitted. A new request is admitted while the callable
/// has fewer than 64; after that, the call belongs in the callable's shared
/// summary. The bound keeps the summary space finite, so a recursion whose
/// requests keep changing still converges.
#[derive(Clone, Debug)]
pub struct SummaryBudget<T> {
    admitted: HashMap<LinkTarget, HashSet<T>>,
}

impl<T> Default for SummaryBudget<T> {
    fn default() -> Self {
        Self {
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
        } else if admitted.len() < PER_TARGET {
            admitted.insert(request.clone());
            Some(request.clone())
        } else {
            None
        }
    }
}
