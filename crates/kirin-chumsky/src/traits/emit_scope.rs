use std::cell::Cell;
use std::collections::hash_map::Entry;
use std::hash::BuildHasher;

use kirin_ir::SSAValue;
use rustc_hash::{FxBuildHasher, FxHashMap};

use super::EmitError;

type Names = FxHashMap<String, SSAValue>;

/// The SSA scope stack, innermost last. A graph's unresolved uses stay
/// apart from its definitions so they can move to an enclosing graph when it
/// closes. The two stacks are kept apart so a lookup touches one compact map
/// per level. The pending maps are consulted only for a name that is pending
/// somewhere, and then only at the levels that have pending names and are no
/// deeper than the deepest level the name was pending at.
pub(super) struct SSAScopes {
    defined: Vec<Names>,
    pending: Vec<Names>,
    /// The levels whose pending map is non-empty, in increasing order.
    pending_levels: Vec<usize>,
    /// Where each pending name may be pending, keyed by the name's hash so
    /// recording a name allocates nothing. Names sharing a hash share an
    /// entry, which can only send a lookup to the pending maps needlessly.
    pending_names: FxHashMap<u64, PendingName>,
}

/// The pending levels of the names with one hash.
#[derive(Default)]
struct PendingName {
    /// How many levels have one of the names pending. Moving pending names
    /// between levels leaves it unchanged.
    levels: usize,
    /// No level deeper than this has one of the names pending. Moving
    /// pending names outward keeps it a bound without updating it, so a
    /// lookup that reaches the pending maps for the only pending name of its
    /// hash lowers it to the level the name is pending at.
    deepest: Cell<usize>,
}

impl Default for SSAScopes {
    fn default() -> Self {
        Self {
            defined: vec![Names::default()],
            pending: vec![Names::default()],
            pending_levels: Vec::new(),
            pending_names: FxHashMap::default(),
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
            for name in pending.into_keys() {
                self.forget_pending(&name);
            }
        }
        self.unmark_above(self.len());
    }

    /// Search from the innermost scope out to scope `from`. Only levels no
    /// deeper than the name's deepest pending level can hold it pending, so
    /// the definitions above that bound are checked first, then the pending
    /// levels, then only the definitions that would shadow the pending name.
    pub(super) fn lookup(&self, from: usize, name: &str) -> Option<SSAValue> {
        let defined = |low: usize, high: usize| {
            self.defined[low..high]
                .iter()
                .rev()
                .find_map(|names| names.get(name).copied())
        };
        let top = self.len();
        let Some(pending) = self
            .pending_name(from, name)
            .filter(|pending| pending.deepest.get() >= from)
        else {
            return defined(from, top);
        };
        let bound = (pending.deepest.get() + 1).min(top);
        if let Some(ssa) = defined(bound, top) {
            return Some(ssa);
        }
        // The only pending name of its hash is searched for past `from`, so
        // its bound becomes exact even when it is pending further out.
        let only = pending.levels == 1;
        let found = self
            .pending_levels_to_search(if only { 0 } else { from }, pending)
            .find_map(|level| self.pending[level].get(name).map(|ssa| (level, *ssa)));
        if let (true, Some((level, _))) = (only, found) {
            pending.deepest.set(level);
        }
        match found.filter(|(level, _)| *level >= from) {
            Some((level, ssa)) => defined(level + 1, bound).or(Some(ssa)),
            None => defined(from, bound),
        }
    }

    /// The pending entry of `name`'s hash when some level at or above
    /// `floor` has pending names: none when `name` is pending nowhere, so a
    /// defined name costs one probe per level, plus one, however many levels
    /// have pending names.
    fn pending_name(&self, floor: usize, name: &str) -> Option<&PendingName> {
        match self.pending_levels.last() {
            Some(innermost) if *innermost >= floor => self.pending_names.get(&name_hash(name)),
            _ => None,
        }
    }

    /// The levels at or above `floor`, innermost first, whose pending map may
    /// hold a name of `pending`'s hash: none deeper than where it is pending,
    /// so a name pending at an outer level skips the pending maps nested
    /// inside it.
    fn pending_levels_to_search(
        &self,
        floor: usize,
        pending: &PendingName,
    ) -> impl Iterator<Item = usize> {
        let deepest = pending.deepest.get();
        let end = self
            .pending_levels
            .partition_point(|level| *level <= deepest);
        self.pending_levels[..end]
            .iter()
            .rev()
            .take_while(move |level| **level >= floor)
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

    /// Record a use of `name` at `scope` whose definition is still to come.
    /// It replaces any binding of `name` at `scope`, which an isolated scope
    /// above it may have hidden from the use.
    pub(super) fn record_forward_reference(&mut self, scope: usize, name: &str, ssa: SSAValue) {
        if self.pending[scope].insert(name.to_owned(), ssa).is_none() {
            self.defined[scope].remove(name);
            let pending = self.pending_names.entry(name_hash(name)).or_default();
            pending.levels += 1;
            pending.deepest.set(pending.deepest.get().max(scope));
        }
        self.mark(scope);
    }

    pub(super) fn take_forward_reference(&mut self, name: &str) -> Option<SSAValue> {
        let top = self.len() - 1;
        let (name, ssa) = self.pending[top].remove_entry(name)?;
        if self.pending[top].is_empty() {
            self.unmark_above(top);
        }
        self.forget_pending(&name);
        self.defined[top].insert(name, ssa);
        Some(ssa)
    }

    /// Leave the innermost scope's unresolved uses to scope `outer` when
    /// it encloses it, or report the first undefined name.
    pub(super) fn close(&mut self, outer: Option<usize>) -> Result<(), EmitError> {
        let top = self.len() - 1;
        let (current, enclosing) = self
            .pending
            .split_last_mut()
            .expect("scope stack is never empty");
        if current.is_empty() {
            return Ok(());
        }
        if let Some(outer) = outer.filter(|index| *index < top) {
            let target = &mut enclosing[outer];
            // Uses already visible in the enclosing graph share its binding,
            // so the two sets of pending names are disjoint. Move the smaller
            // set to avoid rehashing every name at each level of nesting.
            let swapped = current.len() > target.len();
            if swapped {
                std::mem::swap(current, target);
            }
            // Should a name still be pending in both, it stays pending at
            // one level fewer, under the enclosing graph's binding.
            let mut merged = Vec::new();
            for (name, ssa) in current.drain() {
                match target.entry(name) {
                    Entry::Vacant(entry) => {
                        entry.insert(ssa);
                    }
                    Entry::Occupied(mut entry) => {
                        if swapped {
                            entry.insert(ssa);
                        }
                        merged.push(entry.key().clone());
                    }
                }
            }
            for name in merged {
                self.forget_pending(&name);
            }
            self.unmark_above(top);
            self.mark(outer);
        } else if let Some((name, _)) = current.iter().min_by_key(|(_, ssa)| **ssa) {
            // Placeholders are allocated on first use in an append-only arena.
            // Its order preserves deterministic diagnostics across map merges.
            return Err(EmitError::UndefinedSSA(name.clone()));
        }
        Ok(())
    }

    /// Record that one level no longer has `name` pending.
    fn forget_pending(&mut self, name: &str) {
        if let Entry::Occupied(mut pending) = self.pending_names.entry(name_hash(name)) {
            pending.get_mut().levels -= 1;
            if pending.get().levels == 0 {
                pending.remove();
            }
        }
    }

    /// Record that `level` has pending names.
    fn mark(&mut self, level: usize) {
        if let Err(index) = self.pending_levels.binary_search(&level) {
            self.pending_levels.insert(index, level);
        }
    }

    /// Forget the levels at or above `level`, whose pending maps are empty
    /// or gone.
    fn unmark_above(&mut self, level: usize) {
        let below = self.pending_levels.partition_point(|index| *index < level);
        self.pending_levels.truncate(below);
    }
}

fn name_hash(name: &str) -> u64 {
    FxBuildHasher.hash_one(name)
}

#[cfg(test)]
mod tests {
    use kirin_ir::{SSAValue, TestSSAValue};

    use super::SSAScopes;

    fn ssa(id: usize) -> SSAValue {
        TestSSAValue(id).into()
    }

    /// The pending levels a lookup of `name` from `floor` would check.
    fn search(scopes: &SSAScopes, floor: usize, name: &str) -> Vec<usize> {
        scopes
            .pending_name(floor, name)
            .map_or_else(Vec::new, |pending| {
                scopes.pending_levels_to_search(floor, pending).collect()
            })
    }

    #[test]
    fn lookups_check_only_levels_with_pending_names() {
        let mut scopes = SSAScopes::default();
        scopes.register("x".into(), ssa(0)).unwrap();
        scopes.push();
        scopes.record_forward_reference(1, "x", ssa(1));
        scopes.record_forward_reference(1, "y", ssa(2));
        assert_eq!(scopes.pending_levels, [1]);
        // A pending name shadows an outer definition like a defined one.
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(1)));

        assert_eq!(scopes.take_forward_reference("x"), Some(ssa(1)));
        assert_eq!(scopes.pending_levels, [1]);
        scopes.close(Some(0)).unwrap();
        assert_eq!(scopes.pending_levels, [0]);
        scopes.pop();
        assert_eq!(scopes.lookup(0, "y"), Some(ssa(2)));

        // An outer pending name stays visible through deep nesting, while
        // levels without pending names are never added to the index.
        for _ in 0..4 {
            scopes.push();
        }
        assert_eq!(scopes.pending_levels, [0]);
        assert_eq!(scopes.lookup(0, "y"), Some(ssa(2)));
        // A deeper definition shadows the outer pending name, and a deeper
        // pending name shadows an outer definition.
        scopes.register("y".into(), ssa(4)).unwrap();
        assert_eq!(scopes.lookup(0, "y"), Some(ssa(4)));
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(0)));
        scopes.record_forward_reference(3, "x", ssa(5));
        assert_eq!(scopes.pending_levels, [0, 3]);
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(5)));
        assert_eq!(scopes.lookup(4, "x"), None);
        scopes.pop();
        scopes.pop();
        assert_eq!(scopes.pending_levels, [0]);
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(0)));
        scopes.pop();
        scopes.pop();

        scopes.push();
        scopes.record_forward_reference(1, "z", ssa(3));
        scopes.pop();
        assert_eq!(scopes.pending_levels, [0]);
        assert!(scopes.close(None).is_err());
        assert_eq!(scopes.take_forward_reference("y"), Some(ssa(2)));
        assert!(scopes.pending_levels.is_empty());
        assert_eq!(scopes.lookup(0, "y"), Some(ssa(2)));
        assert_eq!(scopes.lookup(0, "z"), None);
    }

    #[test]
    fn names_pending_nowhere_skip_every_pending_map() {
        let mut scopes = SSAScopes::default();
        scopes.register("p".into(), ssa(0)).unwrap();
        for level in 1..=8 {
            scopes.push();
            scopes.record_forward_reference(level, &format!("f{level}"), ssa(level));
        }
        assert_eq!(scopes.pending_levels, [1, 2, 3, 4, 5, 6, 7, 8]);
        // Every level has a pending name, but `p` is pending at none.
        assert!(search(&scopes, 1, "p").is_empty());
        assert_eq!(scopes.lookup(0, "p"), Some(ssa(0)));
        // A name pending at an outer level skips the levels nested inside it.
        assert_eq!(search(&scopes, 1, "f3"), [3, 2, 1]);
        assert_eq!(scopes.lookup(0, "f3"), Some(ssa(3)));

        // A name pending at two levels stays searchable until both resolve,
        // whether by definition, by merging or by popping.
        scopes.record_forward_reference(5, "f8", ssa(9));
        assert_eq!(scopes.pending_names[&super::name_hash("f8")].levels, 2);
        assert_eq!(scopes.take_forward_reference("f8"), Some(ssa(8)));
        // The lookup also lowers the bound to where `f8` is still pending.
        assert_eq!(scopes.lookup(1, "f8"), Some(ssa(8)));
        assert_eq!(scopes.lookup(1, "f7"), Some(ssa(7)));
        scopes.close(Some(7)).unwrap();
        scopes.pop();
        assert_eq!(search(&scopes, 0, "f8"), [5, 4, 3, 2, 1]);
        scopes.record_forward_reference(7, "f5", ssa(10));
        scopes.close(Some(5)).unwrap();
        assert_eq!(scopes.pending_names[&super::name_hash("f5")].levels, 1);
        scopes.pop();
        while scopes.len() > 1 {
            scopes.pop();
        }
        assert!(scopes.pending_names.is_empty());
        assert!(scopes.pending_levels.is_empty());
        assert_eq!(scopes.lookup(0, "f8"), None);
    }

    #[test]
    fn merging_a_name_pending_in_both_keeps_the_enclosing_binding() {
        // Without and with the swap that moves the smaller set.
        for extra in [0, 2] {
            let mut scopes = SSAScopes::default();
            scopes.record_forward_reference(0, "x", ssa(0));
            scopes.push();
            scopes.record_forward_reference(1, "x", ssa(1));
            for i in 0..extra {
                scopes.record_forward_reference(1, &format!("y{i}"), ssa(2 + i));
            }
            scopes.close(Some(0)).unwrap();
            scopes.pop();
            assert_eq!(scopes.lookup(0, "x"), Some(ssa(0)));
            assert_eq!(scopes.pending_names[&super::name_hash("x")].levels, 1);
        }
    }

    #[test]
    fn finding_a_name_moved_outward_lowers_its_deepest_level() {
        // Without and with the swap that moves the smaller set.
        for extra in [0, 2] {
            let mut scopes = SSAScopes::default();
            scopes.push();
            scopes.record_forward_reference(1, "a", ssa(0));
            scopes.push();
            scopes.push();
            scopes.record_forward_reference(3, "z", ssa(1));
            for i in 0..extra {
                scopes.record_forward_reference(3, &format!("y{i}"), ssa(2 + i));
            }
            scopes.close(Some(1)).unwrap();
            scopes.pop();
            // A later nested graph has pending names of its own.
            scopes.record_forward_reference(2, "b", ssa(8));
            scopes.push();
            scopes.record_forward_reference(3, "c", ssa(9));
            // `z` moved to level 1, so after one lookup finds it there, the
            // levels nested inside are no longer searched for it.
            assert_eq!(search(&scopes, 0, "z"), [3, 2, 1]);
            assert_eq!(scopes.lookup(0, "z"), Some(ssa(1)));
            assert_eq!(search(&scopes, 0, "z"), [1]);
            assert_eq!(scopes.lookup(0, "z"), Some(ssa(1)));
            // A name pending at two levels keeps its bound.
            scopes.record_forward_reference(3, "a", ssa(10));
            assert_eq!(scopes.lookup(0, "a"), Some(ssa(10)));
            assert_eq!(search(&scopes, 0, "a"), [3, 2, 1]);
        }
    }

    #[test]
    fn a_lookup_a_definition_satisfies_lowers_a_moved_names_bound() {
        let mut scopes = SSAScopes::default();
        scopes.push();
        scopes.push();
        scopes.record_forward_reference(2, "x", ssa(0));
        scopes.close(Some(0)).unwrap();
        scopes.pop();
        // `x` moved to level 0, and a definition at level 1 shadows it.
        scopes.register("x".into(), ssa(1)).unwrap();
        scopes.push();
        scopes.record_forward_reference(2, "y", ssa(2));
        assert_eq!(search(&scopes, 2, "x"), [2]);
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(1)));
        // The lookup found `x` pending only below its floor, so levels
        // nested inside the definition are no longer searched for it.
        assert!(search(&scopes, 2, "x").is_empty());
        assert_eq!(search(&scopes, 0, "x"), [0]);
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(1)));
        assert_eq!(scopes.lookup(2, "x"), None);
    }
}
