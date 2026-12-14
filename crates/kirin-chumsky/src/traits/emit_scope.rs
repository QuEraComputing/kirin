use std::collections::hash_map::Entry;

use kirin_ir::SSAValue;
use rustc_hash::FxHashMap;

use super::EmitError;

/// A name belongs to exactly one map. A graph's unresolved uses stay
/// separate so they can move to an enclosing graph when this one closes.
#[derive(Default)]
pub(super) struct SSAScope {
    defined: FxHashMap<String, SSAValue>,
    pending: FxHashMap<String, SSAValue>,
}

impl SSAScope {
    pub(super) fn lookup(&self, name: &str) -> Option<SSAValue> {
        self.defined
            .get(name)
            .or_else(|| self.pending.get(name))
            .copied()
    }

    pub(super) fn register(&mut self, name: String, ssa: SSAValue) -> Result<(), EmitError> {
        if self.pending.contains_key(&name) {
            return Err(EmitError::DuplicateSSA(name));
        }
        match self.defined.entry(name) {
            Entry::Occupied(entry) => Err(EmitError::DuplicateSSA(entry.key().clone())),
            Entry::Vacant(entry) => {
                entry.insert(ssa);
                Ok(())
            }
        }
    }

    pub(super) fn record_forward_reference(&mut self, name: &str, ssa: SSAValue) {
        self.pending.insert(name.to_owned(), ssa);
    }

    pub(super) fn take_forward_reference(&mut self, name: &str) -> Option<SSAValue> {
        let (name, ssa) = self.pending.remove_entry(name)?;
        self.defined.insert(name, ssa);
        Some(ssa)
    }

    pub(super) fn close(&mut self, outer: Option<&mut Self>) -> Result<(), EmitError> {
        if let Some(outer) = outer {
            // Uses already visible in the enclosing graph share its binding,
            // so the two sets of pending names are disjoint. Move the smaller
            // set to avoid rehashing every name at each level of nesting.
            if self.pending.len() > outer.pending.len() {
                std::mem::swap(&mut self.pending, &mut outer.pending);
            }
            outer.pending.extend(self.pending.drain());
        } else if let Some((name, _)) = self.pending.iter().min_by_key(|(_, ssa)| **ssa) {
            // Placeholders are allocated on first use in an append-only arena.
            // Its order preserves deterministic diagnostics across map merges.
            return Err(EmitError::UndefinedSSA(name.clone()));
        }
        Ok(())
    }
}
