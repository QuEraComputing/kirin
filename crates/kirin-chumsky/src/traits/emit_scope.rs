use std::borrow::Cow;
use std::collections::hash_map::Entry;

use kirin_ir::SSAValue;
use rustc_hash::FxHashMap;
use smallvec::SmallVec;

use super::EmitError;

/// A name's bytes, stored inline when short, as most SSA names are, so
/// binding one allocates nothing. Looked up by `str::as_bytes`.
type Key = SmallVec<[u8; INLINE]>;
const INLINE: usize = 8;
type Names = FxHashMap<Key, SSAValue>;
type Pending = FxHashMap<String, SSAValue>;

/// The SSA scope stack, innermost last. Each level maps every name bound
/// there, defined or still pending, so a lookup probes one map per level
/// whatever is pending anywhere. A level's unresolved uses are also kept in
/// a map of their own, so a definition finds its use and a closing graph
/// hands its unresolved uses outward without scanning other levels.
pub(super) struct SSAScopes {
    /// Every name bound at each level: definitions and pending uses.
    names: Vec<Names>,
    /// The uses recorded at each level whose definition is still to come.
    /// Each is also bound in `names` at the same level.
    pending: Vec<Pending>,
}

impl Default for SSAScopes {
    fn default() -> Self {
        Self {
            names: vec![Names::default()],
            pending: vec![Pending::default()],
        }
    }
}

impl SSAScopes {
    pub(super) fn len(&self) -> usize {
        self.names.len()
    }

    pub(super) fn push(&mut self) {
        self.names.push(Names::default());
        self.pending.push(Pending::default());
    }

    pub(super) fn pop(&mut self) {
        self.names.pop();
        self.pending.pop();
    }

    /// Forget every binding, defined or pending, of a value numbered
    /// `first` or later, as after the IR that created them is undone. Costs
    /// the number of names bound.
    pub(super) fn forget_from(&mut self, first: SSAValue) {
        for names in &mut self.names {
            names.retain(|_, ssa| *ssa < first);
        }
        for pending in &mut self.pending {
            pending.retain(|_, ssa| *ssa < first);
        }
    }

    /// Search from the innermost scope out to scope `from`. Inlined, like
    /// the generic `EmitContext` methods that call it.
    #[inline]
    pub(super) fn lookup(&self, from: usize, name: &str) -> Option<SSAValue> {
        self.names[from..]
            .iter()
            .rev()
            .find_map(|names| names.get(name.as_bytes()).copied())
    }

    #[inline]
    pub(super) fn register(&mut self, name: Cow<'_, str>, ssa: SSAValue) -> Result<(), EmitError> {
        let top = self.names.last_mut().expect("scope stack is never empty");
        // A long owned name moves its buffer into the key. A short one is
        // copied inline, since `from_vec` keeps any buffer with spare
        // capacity on the heap.
        let key = match name {
            Cow::Owned(name) if name.len() > INLINE => Key::from_vec(name.into_bytes()),
            name => Key::from_slice(name.as_bytes()),
        };
        match top.entry(key) {
            // The bound key holds the same bytes, which came from a `str`.
            Entry::Occupied(entry) => Err(EmitError::DuplicateSSA(
                String::from_utf8_lossy(entry.key()).into_owned(),
            )),
            Entry::Vacant(entry) => {
                entry.insert(ssa);
                Ok(())
            }
        }
    }

    /// Record a use of `name` at `scope` whose definition is still to come.
    /// It replaces any binding of `name` at `scope`, which an isolated scope
    /// above it may have hidden from the use.
    #[inline]
    pub(super) fn record_forward_reference(&mut self, scope: usize, name: &str, ssa: SSAValue) {
        self.names[scope].insert(Key::from_slice(name.as_bytes()), ssa);
        self.pending[scope].insert(name.to_owned(), ssa);
    }

    /// The use of `name` pending in the innermost scope, which a definition
    /// there resolves. Its binding stays.
    #[inline]
    pub(super) fn take_forward_reference(&mut self, name: &str) -> Option<SSAValue> {
        self.pending
            .last_mut()
            .expect("scope stack is never empty")
            .remove(name)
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
            // A name the enclosing graph already binds keeps that binding.
            let names = &mut self.names[outer];
            for (name, ssa) in current.iter() {
                if !names.contains_key(name.as_bytes()) {
                    names.insert(Key::from_slice(name.as_bytes()), *ssa);
                }
            }
            let target = &mut enclosing[outer];
            // Uses already visible in the enclosing graph share its binding,
            // so the two sets of pending names are usually disjoint. Move the
            // smaller set.
            let swapped = current.len() > target.len();
            if swapped {
                std::mem::swap(current, target);
            }
            // Should a name still be pending in both, it stays pending once,
            // under the enclosing graph's binding.
            for (name, ssa) in current.drain() {
                match target.entry(name) {
                    Entry::Vacant(entry) => {
                        entry.insert(ssa);
                    }
                    Entry::Occupied(mut entry) => {
                        if swapped {
                            entry.insert(ssa);
                        }
                    }
                }
            }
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
    use crate::traits::EmitError;

    fn ssa(id: usize) -> SSAValue {
        TestSSAValue(id).into()
    }

    #[test]
    fn pending_names_bind_like_definitions() {
        let mut scopes = SSAScopes::default();
        scopes.register("x".into(), ssa(0)).unwrap();
        scopes.push();
        scopes.record_forward_reference(1, "x", ssa(1));
        // A pending name shadows an outer definition, and a later
        // definition in its own scope is a duplicate unless it resolves it.
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(1)));
        assert_eq!(
            scopes.register("x".into(), ssa(2)),
            Err(EmitError::DuplicateSSA("x".into()))
        );
        scopes.push();
        assert_eq!(scopes.take_forward_reference("x"), None);
        scopes.register("x".into(), ssa(3)).unwrap();
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(3)));
        // An isolated lookup does not see the levels beneath it.
        assert_eq!(scopes.lookup(2, "x"), Some(ssa(3)));
        scopes.pop();
        assert_eq!(scopes.lookup(1, "x"), Some(ssa(1)));
        assert_eq!(scopes.take_forward_reference("x"), Some(ssa(1)));
        assert_eq!(scopes.take_forward_reference("x"), None);
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(1)));
        scopes.close(None).unwrap();
        scopes.pop();
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(0)));
    }

    #[test]
    fn names_of_every_length_bind_and_report_duplicates() {
        let mut scopes = SSAScopes::default();
        // Around the inline capacity, a longer name sharing its prefix, and
        // a multibyte character straddling it; borrowed and owned.
        for (i, name) in ["x", "01234567", "012345678", "0123456λ"]
            .into_iter()
            .enumerate()
        {
            scopes.register(name.into(), ssa(i)).unwrap();
            assert_eq!(scopes.lookup(0, name), Some(ssa(i)));
            assert_eq!(
                scopes.register(name.to_owned().into(), ssa(i + 10)),
                Err(EmitError::DuplicateSSA(name.to_owned()))
            );
            assert_eq!(scopes.lookup(0, name), Some(ssa(i)));
            scopes.push();
            scopes.record_forward_reference(1, name, ssa(i + 20));
            assert_eq!(scopes.lookup(0, name), Some(ssa(i + 20)));
            scopes.close(Some(0)).unwrap();
            scopes.pop();
            // The outer definition keeps its binding; the moved use stays
            // pending there.
            assert_eq!(scopes.lookup(0, name), Some(ssa(i)));
            assert_eq!(scopes.take_forward_reference(name), Some(ssa(i + 20)));
        }
    }

    #[test]
    fn forgetting_drops_only_later_values() {
        let mut scopes = SSAScopes::default();
        scopes.register("old".into(), ssa(0)).unwrap();
        scopes.push();
        scopes.register("new".into(), ssa(1)).unwrap();
        scopes.record_forward_reference(0, "later", ssa(2));
        scopes.forget_from(ssa(1));
        assert_eq!(scopes.lookup(0, "old"), Some(ssa(0)));
        assert_eq!(scopes.lookup(0, "new"), None);
        assert_eq!(scopes.lookup(0, "later"), None);
        scopes.pop();
        scopes.close(None).unwrap();
    }

    #[test]
    fn closing_moves_pending_names_outward() {
        // Without and with the swap that moves the smaller set.
        for extra in [0, 2] {
            let mut scopes = SSAScopes::default();
            scopes.register("d".into(), ssa(0)).unwrap();
            scopes.record_forward_reference(0, "x", ssa(1));
            scopes.push();
            // Hidden from the inner graph, as by an isolated scope.
            scopes.record_forward_reference(1, "x", ssa(2));
            scopes.record_forward_reference(1, "d", ssa(3));
            scopes.record_forward_reference(1, "z", ssa(4));
            for i in 0..extra {
                scopes.record_forward_reference(1, &format!("y{i}"), ssa(5 + i));
            }
            scopes.close(Some(0)).unwrap();
            scopes.pop();
            // The enclosing graph's bindings stay, and the moved names
            // become visible there.
            assert_eq!(scopes.lookup(0, "x"), Some(ssa(1)));
            assert_eq!(scopes.lookup(0, "d"), Some(ssa(0)));
            assert_eq!(scopes.lookup(0, "z"), Some(ssa(4)));
            assert_eq!(scopes.take_forward_reference("x"), Some(ssa(1)));
            assert_eq!(scopes.take_forward_reference("x"), None);
            assert_eq!(scopes.take_forward_reference("z"), Some(ssa(4)));
            for i in 0..extra {
                assert_eq!(
                    scopes.take_forward_reference(&format!("y{i}")),
                    Some(ssa(5 + i))
                );
            }
            // `d` was defined in the enclosing graph and stays unresolved.
            assert_eq!(scopes.close(None), Err(EmitError::UndefinedSSA("d".into())));
        }
    }

    #[test]
    fn the_first_recorded_undefined_name_is_reported() {
        // The inner graph has fewer, then more pending names than the outer.
        for (outer, inner) in [(3, 1), (1, 3)] {
            let mut scopes = SSAScopes::default();
            for i in 0..outer {
                scopes.record_forward_reference(0, &format!("o{i}"), ssa(10 + i));
            }
            scopes.push();
            scopes.record_forward_reference(1, "first", ssa(0));
            for i in 1..inner {
                scopes.record_forward_reference(1, &format!("i{i}"), ssa(20 + i));
            }
            scopes.close(Some(0)).unwrap();
            scopes.pop();
            assert_eq!(
                scopes.close(None),
                Err(EmitError::UndefinedSSA("first".into()))
            );
        }
    }

    #[test]
    fn a_deep_definition_shadows_a_name_pending_in_hidden_graphs() {
        // `x` is pending in two graphs an isolated scope hides from each
        // other, and defined deep inside the second.
        let mut scopes = SSAScopes::default();
        scopes.record_forward_reference(0, "x", ssa(0));
        scopes.push();
        let isolated = scopes.len();
        scopes.push();
        scopes.record_forward_reference(isolated, "x", ssa(1));
        for _ in 0..8 {
            scopes.push();
        }
        let top = scopes.len() - 1;
        scopes.record_forward_reference(top, "x", ssa(2));
        assert_eq!(scopes.take_forward_reference("x"), Some(ssa(2)));
        assert_eq!(scopes.lookup(isolated, "x"), Some(ssa(2)));
        scopes.close(Some(isolated)).unwrap();
        scopes.pop();
        assert_eq!(scopes.lookup(isolated, "x"), Some(ssa(1)));
        while scopes.len() > isolated + 1 {
            scopes.pop();
        }
        assert_eq!(scopes.take_forward_reference("x"), Some(ssa(1)));
        scopes.close(Some(0)).unwrap();
        scopes.pop();
        scopes.pop();
        assert_eq!(scopes.lookup(0, "x"), Some(ssa(0)));
        assert_eq!(scopes.take_forward_reference("x"), Some(ssa(0)));
        scopes.close(None).unwrap();
    }
}
