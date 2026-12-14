use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::hash::BuildHasher;

use kirin_ir::SSAValue;
use rustc_hash::{FxBuildHasher, FxHashMap};
use smallvec::SmallVec;

use super::EmitError;

// A definition already has a name in the IR. Keep common short spellings
// inline in the scope map, with byte-slice lookups for both short and long names.
type Defined = FxHashMap<SmallVec<[u8; 8]>, SSAValue>;
type Pending = FxHashMap<String, SSAValue>;

/// The SSA scope stack, innermost last. A name of scope `i` is in exactly
/// one of `defined[i]` and `pending[i]`; a graph's unresolved uses stay
/// separate so they can move to an enclosing graph when it closes. The two
/// stacks are kept apart so a lookup touches one compact map per level. The
/// pending maps are consulted only for a name that is pending somewhere, and
/// then only at the levels that have pending names.
pub(super) struct SSAScopes {
    defined: Vec<Defined>,
    pending: Vec<Pending>,
    /// The levels whose pending map is non-empty, in increasing order.
    pending_levels: Vec<usize>,
    /// How many levels have each pending name, keyed by the name's hash so
    /// recording a name allocates nothing. Names sharing a hash share a
    /// count, which can only send a lookup to the pending maps needlessly.
    /// Moving pending names between levels leaves it unchanged.
    pending_counts: FxHashMap<u64, usize>,
}

impl Default for SSAScopes {
    fn default() -> Self {
        Self {
            defined: vec![Defined::default()],
            pending: vec![Pending::default()],
            pending_levels: Vec::new(),
            pending_counts: FxHashMap::default(),
        }
    }
}

impl SSAScopes {
    pub(super) fn len(&self) -> usize {
        self.defined.len()
    }

    pub(super) fn push(&mut self) {
        self.defined.push(Defined::default());
        self.pending.push(Pending::default());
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

    /// Search from the innermost scope out to scope `from`. The innermost
    /// definition bounds the search; a pending name can shadow it only from
    /// a deeper level, and only levels with pending names are checked.
    pub(super) fn lookup(&self, from: usize, name: &str) -> Option<SSAValue> {
        let defined = self.defined[from..]
            .iter()
            .enumerate()
            .rev()
            .find_map(|(level, names)| names.get(name.as_bytes()).map(|ssa| (from + level, *ssa)));
        let floor = defined.map_or(from, |(level, _)| level + 1);
        self.pending_levels_to_search(floor, name)
            .find_map(|level| self.pending[level].get(name).copied())
            .or(defined.map(|(_, ssa)| ssa))
    }

    /// The levels at or above `floor`, innermost first, whose pending map may
    /// hold `name`: none when `name` is pending nowhere, so a defined name
    /// costs one probe per level, plus one, however many levels have pending
    /// names.
    fn pending_levels_to_search(&self, floor: usize, name: &str) -> impl Iterator<Item = usize> {
        let candidates = match self.pending_levels.last() {
            Some(innermost)
                if *innermost >= floor && self.pending_counts.contains_key(&name_hash(name)) =>
            {
                self.pending_levels.as_slice()
            }
            _ => &[],
        };
        candidates
            .iter()
            .rev()
            .take_while(move |level| **level >= floor)
            .copied()
    }

    pub(super) fn register(&mut self, name: Cow<'_, str>, ssa: SSAValue) -> Result<(), EmitError> {
        let top = self.len() - 1;
        if self.pending[top].contains_key(name.as_ref()) {
            return Err(EmitError::DuplicateSSA(name.into_owned()));
        }
        let key = match name {
            Cow::Borrowed(name) => SmallVec::from_slice(name.as_bytes()),
            Cow::Owned(name) => SmallVec::from_vec(name.into_bytes()),
        };
        match self.defined[top].entry(key) {
            Entry::Occupied(entry) => {
                let name = str::from_utf8(entry.key()).expect("keys come from UTF-8 names");
                Err(EmitError::DuplicateSSA(name.to_owned()))
            }
            Entry::Vacant(entry) => {
                entry.insert(ssa);
                Ok(())
            }
        }
    }

    pub(super) fn record_forward_reference(&mut self, scope: usize, name: &str, ssa: SSAValue) {
        if self.pending[scope].insert(name.to_owned(), ssa).is_none() {
            *self.pending_counts.entry(name_hash(name)).or_default() += 1;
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
        self.defined[top].insert(SmallVec::from_vec(name.into_bytes()), ssa);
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
            if current.len() > target.len() {
                std::mem::swap(current, target);
            }
            // Should a name still be pending in both, it stays pending at
            // one level fewer.
            let mut merged = Vec::new();
            for (name, ssa) in current.drain() {
                match target.entry(name) {
                    Entry::Vacant(entry) => {
                        entry.insert(ssa);
                    }
                    Entry::Occupied(mut entry) => {
                        entry.insert(ssa);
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
        if let Entry::Occupied(mut count) = self.pending_counts.entry(name_hash(name)) {
            *count.get_mut() -= 1;
            if *count.get() == 0 {
                count.remove();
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

    #[test]
    fn definition_keys_preserve_entire_names_and_duplicate_errors() {
        let mut scopes = SSAScopes::default();
        // Include the inline boundary, a longer name sharing that prefix
        // and a multibyte character straddling the boundary.
        for (i, name) in ["x", "01234567", "012345678", "0123456λ"]
            .into_iter()
            .enumerate()
        {
            scopes.register(name.into(), ssa(i)).unwrap();
            assert_eq!(scopes.lookup(0, name), Some(ssa(i)));
            assert_eq!(
                scopes.register(name.to_owned().into(), ssa(i + 1)),
                Err(super::EmitError::DuplicateSSA(name.to_owned()))
            );
            assert_eq!(scopes.lookup(0, name), Some(ssa(i)));

            scopes.push();
            scopes.record_forward_reference(1, name, ssa(i + 1));
            assert_eq!(scopes.take_forward_reference(name), Some(ssa(i + 1)));
            assert_eq!(scopes.lookup(0, name), Some(ssa(i + 1)));
            scopes.pop();
            assert_eq!(scopes.lookup(0, name), Some(ssa(i)));
        }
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
        assert_eq!(scopes.pending_levels_to_search(1, "p").count(), 0);
        assert_eq!(scopes.lookup(0, "p"), Some(ssa(0)));
        assert!(
            scopes
                .pending_levels_to_search(1, "f3")
                .eq([8, 7, 6, 5, 4, 3, 2, 1])
        );
        assert_eq!(scopes.lookup(0, "f3"), Some(ssa(3)));

        // A name pending at two levels stays searchable until both resolve,
        // whether by definition, by merging or by popping.
        scopes.record_forward_reference(5, "f8", ssa(9));
        assert_eq!(scopes.pending_counts[&super::name_hash("f8")], 2);
        assert_eq!(scopes.take_forward_reference("f8"), Some(ssa(8)));
        assert_eq!(scopes.lookup(1, "f8"), Some(ssa(8)));
        assert_eq!(scopes.lookup(1, "f7"), Some(ssa(7)));
        scopes.close(Some(7)).unwrap();
        scopes.pop();
        assert!(
            scopes
                .pending_levels_to_search(0, "f8")
                .eq([7, 6, 5, 4, 3, 2, 1])
        );
        scopes.record_forward_reference(7, "f5", ssa(10));
        scopes.close(Some(5)).unwrap();
        assert_eq!(scopes.pending_counts[&super::name_hash("f5")], 1);
        scopes.pop();
        while scopes.len() > 1 {
            scopes.pop();
        }
        assert!(scopes.pending_counts.is_empty());
        assert!(scopes.pending_levels.is_empty());
        assert_eq!(scopes.lookup(0, "f8"), None);
    }
}
