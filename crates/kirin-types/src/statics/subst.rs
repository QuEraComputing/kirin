use std::convert::Infallible;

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

    /// Replace `Free(var)` with `Bound(d)`, where `d` is its depth in `term`.
    /// The caller should then wrap the resulting `term` in a binder.
    ///
    /// `term` must be locally closed: a `Bound` variable whose binder is
    /// outside `term` is not shifted, so the new binder would capture it.
    pub fn close(&mut self, term: StaticTermId, var: StaticVarId) -> StaticTermId {
        let Ok(closed) = self.map_term::<Infallible>(term, 0, &|statics, _, node, depth| {
            Ok(match *node {
                StaticTerm::Free(x) if x == var => Some(statics.alloc(StaticTerm::Bound(depth))),
                _ => None,
            })
        });
        closed
    }
}
