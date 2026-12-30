use std::collections::HashSet;

use super::{IndexKind, StaticTerm, StaticTermId, StaticVarId, Statics};

impl<S: IndexKind, C> Statics<S, C> {
    /// Whether the free variable `var` occurs in `term`.
    pub fn mentions(&self, term: StaticTermId, var: StaticVarId) -> bool {
        let mut pending = vec![term];
        let mut visited = HashSet::new();
        while let Some(id) = pending.pop() {
            if visited.insert(id) {
                let term = self.term(id);
                if matches!(term, StaticTerm::Free(id) if *id == var) {
                    return true;
                }
                pending.extend(term.children());
            }
        }
        false
    }
}

impl<S: IndexKind, C: PartialEq> Statics<S, C> {
    /// Whether `a` and `b` are structurally equal, possibly at different ids.
    /// Bound variables are de Bruijn indices, so renaming a binder does not
    /// affect equality.
    pub fn term_eq(&self, a: StaticTermId, b: StaticTermId) -> bool {
        use StaticTerm::*;

        let mut pending = vec![(a, b)];
        let mut visited = HashSet::new();
        while let Some((a, b)) = pending.pop() {
            if a == b || !visited.insert((a, b)) {
                continue;
            }
            let (left, right) = (self.term(a), self.term(b));
            let same_shape = match (left, right) {
                (Bound(i), Bound(j)) => i == j,
                (Free(x), Free(y)) => x == y,
                (Lit(x), Lit(y)) => x == y,
                (Constructor(c, xs), Constructor(d, ys)) => c == d && xs.len() == ys.len(),
                (Seq(s, xs), Seq(t, ys)) => s == t && xs.len() == ys.len(),
                (Function(xs, _), Function(ys, _)) => xs.len() == ys.len(),
                (Guard(..), Guard(..)) | (Assert(..), Assert(..)) => true,
                (Forall(s, _), Forall(t, _)) | (Exists(s, _), Exists(t, _)) => s == t,
                _ => false,
            };
            if !same_shape {
                return false;
            }
            pending.extend(left.children().zip(right.children()));
        }
        true
    }
}
