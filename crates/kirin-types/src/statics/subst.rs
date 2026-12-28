use std::convert::Infallible;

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
    ///  2. Shifts all other bound variables by the number of arguments
    ///     i.e. 1 in the case of Forall/Exists, and args.len() in the case of
    ///     a `TypeSig`'s quantifiers.
    ///
    /// The arguments are inserted as they are, so they must be locally
    /// closed: they may contain free variables but no `Bound` variable
    /// without its binder.
    pub fn instantiate(&mut self, term: StaticTermId, args: &[StaticTermId]) -> StaticTermId {
        let k = args.len();

        // Applies the corresponding argument to `term`'s bound variables
        // and shifts all other bound variables.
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

    /// The inverse of [`instantiate`](Self::instantiate): binds the distinct
    /// free variables `vars` in `term`, the first of them outermost, so that
    /// instantiating the result with `Free(vars[0]), …, Free(vars[k - 1])`
    /// gives back `term`.
    ///
    /// Under `depth` binders of `term`, with `k = vars.len()`:
    ///  1. `Free(vars[i])` becomes `Bound(depth + k - 1 - i)`, so the last of
    ///     `vars` is the innermost of the new binders;
    ///  2. a `Bound(j)` already in `term` whose binder is outside `term`
    ///     (`j >= depth`) becomes `Bound(j + k)`. The `k` new binders sit
    ///     between it and its own binder, so its index grows by `k`.
    ///
    /// The caller should then wrap the result in `k` binders, or use it as a
    /// [`TypeSig`](crate::TypeSig) term whose quantifiers are `vars`.
    ///
    /// [`close`](Self::close) is used to build a function's signature. During
    /// inference, every static variable in a function body's terms is `Free`
    /// (e.g. index `n` in a parameter's type `int(n)`). Generalization chooses
    /// which of those static variables become the signature's quantifiers and
    /// existentials. The function's terms (e.g. guards, arguments) are then
    /// *closed* over these newly specified quantifier static variables.
    ///
    /// For example, a parameter type `int(n)` closed over `ā = (n, m)`
    /// becomes `int(Bound(1))`.
    pub fn close(&mut self, term: StaticTermId, vars: &[StaticVarId]) -> StaticTermId {
        let k = vars.len();
        if k == 0 {
            return term;
        }
        let Ok(closed) = self.map_term::<Infallible>(term, 0, &|statics, _, node, depth| {
            Ok(match *node {
                StaticTerm::Free(x) => vars
                    .iter()
                    .position(|var| *var == x)
                    .map(|i| statics.alloc(StaticTerm::Bound(depth + k - 1 - i))),
                StaticTerm::Bound(j) if j >= depth => Some(statics.alloc(StaticTerm::Bound(j + k))),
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
    pub fn substitute(
        &mut self,
        term: StaticTermId,
        replace: &impl Fn(StaticVarId) -> Option<StaticTermId>,
    ) -> StaticTermId {
        let Ok(substituted) = self.map_term::<Infallible>(term, 0, &|_, _, node, _| {
            Ok(match *node {
                StaticTerm::Free(x) => replace(x),
                _ => None,
            })
        });
        substituted
    }
}

impl<B: IndexKind, C> Statics<B, C> {
    /// The free variables of `term`, deduplicated, in the order they first
    /// occur, searching each node's children left to right.
    pub fn free_vars(&self, term: StaticTermId) -> IndexSet<StaticVarId> {
        let mut vars = IndexSet::new();
        self.collect_free_vars(term, &mut vars);
        vars
    }

    fn collect_free_vars(&self, term: StaticTermId, vars: &mut IndexSet<StaticVarId>) {
        use StaticTerm::*;
        match &*self.terms[term] {
            Free(x) => {
                vars.insert(*x);
            }
            Bound(_) | Lit(_) => {}
            Constructor(_, args) | Seq(_, args) => {
                for arg in args {
                    self.collect_free_vars(*arg, vars);
                }
            }
            Guard(p, t) | Assert(p, t) => {
                self.collect_free_vars(*p, vars);
                self.collect_free_vars(*t, vars);
            }
            Forall(_, body) | Exists(_, body) => self.collect_free_vars(*body, vars),
        }
    }
}
