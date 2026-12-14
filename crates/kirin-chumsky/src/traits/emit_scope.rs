use std::collections::hash_map::Entry;

use kirin_ir::SSAValue;
use rustc_hash::FxHashMap;

use super::EmitError;

type Names = FxHashMap<String, SSAValue>;

/// The SSA scope stack, innermost last. A name of scope `i` is in exactly
/// one of `defined[i]` and `pending[i]`; a graph's unresolved uses stay
/// separate so they can move to an enclosing graph when it closes. The two
/// stacks are kept apart so a lookup through scopes without pending names
/// touches one compact map per level.
pub(super) struct SSAScopes {
    defined: Vec<Names>,
    pending: Vec<Names>,
    /// The number of pending names in all scopes. While none are pending,
    /// a lookup skips `pending` entirely.
    pending_len: usize,
}

impl Default for SSAScopes {
    fn default() -> Self {
        Self {
            defined: vec![Names::default()],
            pending: vec![Names::default()],
            pending_len: 0,
        }
    }
}

impl SSAScopes {
    pub(super) fn len(&self) -> usize {
        self.defined.len()
    }

    pub(super) fn push(&mut self) {
        self.defined.push(Names::default());
        self.pending.push(Names::default());
    }

    pub(super) fn pop(&mut self) {
        self.defined.pop();
        if let Some(pending) = self.pending.pop() {
            self.pending_len -= pending.len();
        }
    }

    /// Search from the innermost scope out to scope `from`.
    pub(super) fn lookup(&self, from: usize, name: &str) -> Option<SSAValue> {
        if self.pending_len == 0 {
            return self.defined[from..]
                .iter()
                .rev()
                .find_map(|defined| defined.get(name))
                .copied();
        }
        self.defined[from..]
            .iter()
            .zip(&self.pending[from..])
            .rev()
            .find_map(|(defined, pending)| {
                defined.get(name).or_else(|| {
                    if pending.is_empty() {
                        None
                    } else {
                        pending.get(name)
                    }
                })
            })
            .copied()
    }

    pub(super) fn register(&mut self, name: String, ssa: SSAValue) -> Result<(), EmitError> {
        let top = self.len() - 1;
        if self.pending[top].contains_key(&name) {
            return Err(EmitError::DuplicateSSA(name));
        }
        match self.defined[top].entry(name) {
            Entry::Occupied(entry) => Err(EmitError::DuplicateSSA(entry.key().clone())),
            Entry::Vacant(entry) => {
                entry.insert(ssa);
                Ok(())
            }
        }
    }

    pub(super) fn record_forward_reference(&mut self, scope: usize, name: &str, ssa: SSAValue) {
        if self.pending[scope].insert(name.to_owned(), ssa).is_none() {
            self.pending_len += 1;
        }
    }

    pub(super) fn take_forward_reference(&mut self, name: &str) -> Option<SSAValue> {
        let (name, ssa) = self.pending.last_mut()?.remove_entry(name)?;
        self.pending_len -= 1;
        self.defined.last_mut()?.insert(name, ssa);
        Some(ssa)
    }

    /// Leave the innermost scope's unresolved uses to scope `outer` when
    /// it encloses it, or report the first undefined name.
    pub(super) fn close(&mut self, outer: Option<usize>) -> Result<(), EmitError> {
        let (current, enclosing) = self
            .pending
            .split_last_mut()
            .expect("scope stack is never empty");
        if let Some(outer) = outer.and_then(|index| enclosing.get_mut(index)) {
            // Uses already visible in the enclosing graph share its binding,
            // so the two sets of pending names are disjoint. Move the smaller
            // set to avoid rehashing every name at each level of nesting.
            if current.len() > outer.len() {
                std::mem::swap(current, outer);
            }
            outer.extend(current.drain());
        } else if let Some((name, _)) = current.iter().min_by_key(|(_, ssa)| **ssa) {
            // Placeholders are allocated on first use in an append-only arena.
            // Its order preserves deterministic diagnostics across map merges.
            return Err(EmitError::UndefinedSSA(name.clone()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use kirin_ir::{SSAValue, TestSSAValue};

    use super::SSAScopes;

    fn ssa(id: usize) -> SSAValue {
        TestSSAValue(id).into()
    }

    #[test]
    fn lookups_skip_pending_maps_only_while_no_name_is_pending() {
        let mut scopes = SSAScopes::default();
        scopes.register("x".into(), ssa(0)).unwrap();
        scopes.push();
        scopes.record_forward_reference(1, "x", ssa(1));
        scopes.record_forward_reference(1, "y", ssa(2));
        assert_eq!(scopes.pending_len, 2);
        // A pending name shadows an outer definition like a defined one.
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(1)));

        assert_eq!(scopes.take_forward_reference("x"), Some(ssa(1)));
        assert_eq!(scopes.pending_len, 1);
        scopes.close(Some(0)).unwrap();
        assert_eq!(scopes.pending_len, 1);
        scopes.pop();
        assert_eq!(scopes.lookup(0, "y"), Some(ssa(2)));

        scopes.push();
        scopes.record_forward_reference(1, "z", ssa(3));
        scopes.pop();
        assert_eq!(scopes.pending_len, 1);
        assert!(scopes.close(None).is_err());
        assert_eq!(scopes.take_forward_reference("y"), Some(ssa(2)));
        assert_eq!(scopes.pending_len, 0);
        assert_eq!(scopes.lookup(0, "y"), Some(ssa(2)));
        assert_eq!(scopes.lookup(0, "z"), None);
    }
}
