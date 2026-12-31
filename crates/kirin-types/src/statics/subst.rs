use std::{collections::HashSet, convert::Infallible};

use indexmap::IndexSet;

use super::{IndexKind, StaticTerm, StaticTermId, StaticVarId, Statics};

impl<B: IndexKind, C: Clone> Statics<B, C> {
    /// Apply static arguments to a binder term's body. For example,
    ///   - `∀x:σ. T`: Static argument `a` substitutes for `x` in `T`
    ///   - `∃x:σ. T`: Static argument `a` substitutes for `x` in `T`
    ///   - [`TypeSig`](crate::TypeSig): A statement's static arguments
    ///     substitute for the quantifiers in the signature's guards and
    ///     arguments. Its asserts and results are also under the
    ///     existentials, so they take the static arguments followed by the
    ///     existentials' witnesses.
    ///
    /// The caller is expected to remove the binder term itself (e.g.
    /// [`StaticTerm::Forall`] or [`StaticTerm::Exists`]).
    ///
    /// This function
    ///  1. Replaces `term`'s bound variables with the corresponding argument
    ///     supplied in `args`: `Bound(i)` is replaced by ith arg from the
    ///     back in `args`,
    ///  2. Lowers the variables of binders outside the replaced ones by the
    ///     number of arguments, i.e. 1 in the case of Forall/Exists, and
    ///     args.len() in the case of a `TypeSig`'s quantifiers.
    ///
    /// Variables bound inside `term` stay as they are.
    ///
    /// The arguments are inserted as they are, so they must be locally
    /// closed: they may contain free variables but no `Bound` variable
    /// without its binder.
    ///
    /// # Panics
    ///
    /// Panics if an argument is not locally closed.
    pub fn instantiate(&mut self, term: StaticTermId, args: &[StaticTermId]) -> StaticTermId {
        if args.is_empty() {
            return term;
        }
        assert!(
            args.iter().all(|arg| self.used_binders(*arg).is_empty()),
            "instantiate needs locally closed arguments"
        );
        let k = args.len();

        // Applies the corresponding argument to `term`'s bound variables
        // and lowers those of binders outside the replaced ones.
        let instantiate_bound_with_arg =
            |statics: &mut Statics<B, C>, node: &StaticTerm<B, C>, depth| {
                let StaticTerm::Bound(i) = *node else {
                    return None;
                };
                match i.checked_sub(depth) {
                    None => None,
                    Some(level) if level < k => Some(args[k - 1 - level]),
                    Some(_) => Some(statics.alloc(StaticTerm::Bound(i - k))),
                }
            };

        let Ok(instantiated) = self.map_term::<Infallible>(term, 0, &|statics, _, node, depth| {
            Ok(instantiate_bound_with_arg(statics, node, depth))
        });
        instantiated
    }

    /// Bind the distinct free variables in `vars`, outermost first.
    /// Under `depth` binders, `Free(vars[i])` becomes
    /// `Bound(depth + vars.len() - 1 - i)`.
    ///
    /// Shifts references to binders outside `term` up by `vars.len()`
    /// so the new binders cannot capture them. References to binders
    /// inside `term` are unchanged.
    ///
    /// The caller can wrap the result in one binder per variable, or use
    /// it under the quantifiers of a statement signature. Instantiating
    /// the result with the original free variables gives back `term`.
    ///
    /// Despite the name, the result is usually *not* locally closed: the new
    /// `Bound` variables have no binder until the caller adds one. For
    /// example, closing `int(x)` over `x` gives the open term
    /// `int(Bound(0))`, and only wrapping it in `∀` gives the closed term
    /// `∀. int(Bound(0))`.
    ///
    /// Inference uses this to build a function's signature. Its body's static
    /// variables are `Free` at first, and generalization chooses which of them
    /// become the signature's quantifiers and existentials.
    ///
    /// # Panics
    ///
    /// Panics if `vars` contains a variable twice, or if shifting an existing
    /// bound index would overflow.
    pub fn close(&mut self, term: StaticTermId, vars: &[StaticVarId]) -> StaticTermId {
        if vars.is_empty() {
            return term;
        }
        let k = vars.len();
        assert!(
            (1..k).all(|i| !vars[..i].contains(&vars[i])),
            "close needs distinct variables"
        );
        let Ok(closed) = self.map_term::<Infallible>(term, 0, &|statics, _, node, depth| {
            Ok(match *node {
                StaticTerm::Free(x) => vars
                    .iter()
                    .position(|var| *var == x)
                    .map(|i| statics.alloc(StaticTerm::Bound(depth + (k - 1 - i)))),
                StaticTerm::Bound(i) if i >= depth => {
                    let shifted = i.checked_add(k).expect("bound index overflow in close");
                    Some(statics.alloc(StaticTerm::Bound(shifted)))
                }
                _ => None,
            })
        });
        closed
    }

    /// Replaces each free variable `x` of `term` by `replace(x)`, when
    /// `replace(x)` is `Some`. The replacements are inserted as they are,
    /// so they must be locally closed: they may contain free variables
    /// but no `Bound` variable without its binder.
    ///
    /// Terms that contain no replaced variable are shared, not copied.
    ///
    /// # Panics
    ///
    /// Panics if a replacement is not locally closed.
    pub fn substitute(
        &mut self,
        term: StaticTermId,
        replace: &impl Fn(StaticVarId) -> Option<StaticTermId>,
    ) -> StaticTermId {
        let Ok(substituted) = self.map_term::<Infallible>(term, 0, &|statics, _, node, _| {
            let StaticTerm::Free(x) = *node else {
                return Ok(None);
            };
            let replacement = replace(x);
            assert!(
                replacement.is_none_or(|new| statics.used_binders(new).is_empty()),
                "substitute needs locally closed replacements"
            );
            Ok(replacement)
        });
        substituted
    }
}

impl<B: IndexKind, C> Statics<B, C> {
    /// The free variables of `term`, deduplicated, in the order they first
    /// occur, searching each node's children left to right.
    pub fn free_vars(&self, term: StaticTermId) -> IndexSet<StaticVarId> {
        let mut vars = IndexSet::new();
        let mut pending = vec![term];
        let mut visited = HashSet::new();
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            let term = self.term(id);
            if let StaticTerm::Free(var) = term {
                vars.insert(*var);
            }
            // The stack pops from the end, so the first child goes last
            let first = pending.len();
            pending.extend(term.children());
            pending[first..].reverse();
        }
        vars
    }
}
