use crate::SortError;

use super::{
    BaseSort, IndexSort, Sort, StatementSig, StaticSig, StaticTerm, StaticTermId, Statics, TypeSig,
};

impl<B: IndexSort, C: StaticSig<B>> Statics<B, C> {
    /// The sort of the locally closed `term`.
    /// Locally closed means that there are no `Bound(i)` variables without a
    /// corresponding enclosing binder.
    pub fn check_sort(&self, term: StaticTermId) -> Result<Sort<B>, SortError<B>> {
        self.sort_under(term, &mut Vec::new())
    }

    /// Checks that `sig` is well-formed: every guard and assert has sort
    /// `bool`, and every argument and result has sort `type` or `[type]`.
    /// Guards and arguments are checked under the quantifiers; asserts and
    /// results under the quantifiers and then the existentials.
    ///
    /// The signature must be in prenex form: no argument or result may
    /// contain a `∀`, `∃`, `⊃` or `∧` anywhere; those belong in the
    /// signature's own fields.
    pub fn check_sig(&self, sig: &TypeSig<B>) -> Result<(), SortError<B>> {
        self.check_sig_under(sig, &[])
    }

    /// Checks that `sig` and each of its block signatures are well-formed, as
    /// [`check_sig`](Self::check_sig) does. Each block is checked under the
    /// statement's quantifiers, then its own.
    ///
    /// Every quantifier of the statement must also occur in an argument or
    /// result type entry, unless it is [implicit](StatementSig::implicit).
    pub fn check_statement_sig(&self, sig: &StatementSig<B>) -> Result<(), SortError<B>> {
        self.check_sig(&sig.sig)?;
        for block in &sig.blocks {
            self.check_sig_under(block, &sig.sig.quantifiers)?;
        }
        self.check_quantifiers_used(sig)
    }

    /// Checks that each quantifier of `sig` occurs in an argument or result
    /// type entry, or is implicit. A call's implicit quantifier, may occur
    /// just in the callee's guards: the caller inherits it, and may leave it
    /// open in turn.
    fn check_quantifiers_used(&self, sig: &StatementSig<B>) -> Result<(), SortError<B>> {
        let TypeSig {
            quantifiers,
            args,
            existentials,
            results,
            ..
        } = &sig.sig;
        let k = quantifiers.len();
        for i in 0..k {
            if sig.implicit.iter().any(|implicit| implicit.quantifier == i) {
                continue;
            }
            let in_args = args.iter().any(|&arg| self.mentions_bound(arg, k - 1 - i));
            let in_results = results
                .iter()
                .any(|&result| self.mentions_bound(result, k - 1 - i + existentials.len()));
            if !in_args && !in_results {
                return Err(SortError::UnusedQuantifier {
                    index: i,
                    shown: self.display_sig(&sig.sig).to_string(),
                });
            }
        }
        Ok(())
    }

    /// [`check_sig`](Self::check_sig) with the binders `outer` around `sig`'s
    /// own: the last of `outer` is just outside `sig`'s first quantifier.
    fn check_sig_under(&self, sig: &TypeSig<B>, outer: &[Sort<B>]) -> Result<(), SortError<B>> {
        let context = &mut [outer, &sig.quantifiers].concat();
        for guard in &sig.guards {
            self.expect(*guard, BaseSort::Bool.into(), context)?;
        }
        for arg in &sig.args {
            self.expect_entry(*arg, context)?;
        }
        context.extend(sig.existentials.iter().copied());
        for assert in &sig.asserts {
            self.expect(*assert, BaseSort::Bool.into(), context)?;
        }
        for result in &sig.results {
            self.expect_entry(*result, context)?;
        }
        Ok(())
    }

    /// The sort of `term` under `context` of bound variables.
    /// The last entry is `Bound(0)`.
    fn sort_under(
        &self,
        term: StaticTermId,
        context: &mut Vec<Sort<B>>,
    ) -> Result<Sort<B>, SortError<B>> {
        match &*self.terms[term] {
            StaticTerm::Bound(i) => {
                let Some(index) = context.len().checked_sub(i + 1) else {
                    return Err(SortError::UnboundVar {
                        term,
                        index: *i,
                        depth: context.len(),
                    });
                };

                Ok(context[index])
            }
            StaticTerm::Free(var) => Ok(self.vars[*var].sort),
            StaticTerm::Lit(v) => Ok(v.sort().into()),
            StaticTerm::Constructor(constructor, args) => {
                let sig = constructor.signature();

                // Check that the arguments have the expected sorts
                if args.len() != sig.args.len() {
                    return Err(SortError::ArityMismatch {
                        term,
                        shown: self.display(term, context.len()).to_string(),
                        expected: sig.args.len(),
                        found: args.len(),
                    });
                }
                for (arg, expected) in args.iter().zip(sig.args.iter()) {
                    self.expect(*arg, *expected, context)?;
                }
                Ok(sig.result.into())
            }
            StaticTerm::Seq(element, items) => {
                for item in items {
                    self.expect(*item, Sort::Base(*element), context)?;
                }
                Ok(Sort::Seq(*element))
            }
            StaticTerm::Guard(prop, ty) | StaticTerm::Assert(prop, ty) => {
                self.expect(*prop, BaseSort::Bool.into(), context)?;
                self.expect(*ty, BaseSort::Type.into(), context)?;
                Ok(BaseSort::Type.into())
            }
            StaticTerm::Forall(sort, body) | StaticTerm::Exists(sort, body) => {
                context.push(*sort);
                let checked = self.expect(*body, BaseSort::Type.into(), context);
                context.pop();
                checked?;
                Ok(BaseSort::Type.into())
            }
        }
    }

    /// Checks that `entry`, an argument or result of a [`TypeSig`], has sort
    /// `type` (one value) or `[type]` (a list of values), and that it contains
    /// no binder or proposition.
    fn expect_entry(
        &self,
        entry: StaticTermId,
        context: &mut Vec<Sort<B>>,
    ) -> Result<(), SortError<B>> {
        let found = self.sort_under(entry, context)?;
        if !matches!(
            found,
            Sort::Base(BaseSort::Type) | Sort::Seq(BaseSort::Type)
        ) {
            return Err(SortError::SortMismatch {
                term: entry,
                shown: self.display(entry, context.len()).to_string(),
                expected: BaseSort::Type.into(),
                found,
            });
        }

        match self.find_binder(entry) {
            // The outermost binder found has no binder above it in `entry`,
            // so it is displayed under `context` alone.
            Some(binder) => Err(SortError::NotPrenex {
                term: binder,
                shown: self.display(binder, context.len()).to_string(),
            }),
            None => Ok(()),
        }
    }

    /// The first `∀`, `∃`, `⊃` or `∧` in `term`, searching outermost first.
    fn find_binder(&self, term: StaticTermId) -> Option<StaticTermId> {
        use StaticTerm::*;
        match &*self.terms[term] {
            Forall(..) | Exists(..) | Guard(..) | Assert(..) => Some(term),
            Bound(_) | Free(_) | Lit(_) => None,
            Constructor(_, args) | Seq(_, args) => args.iter().find_map(|a| self.find_binder(*a)),
        }
    }

    /// Checks that `arg`, under all of `context`'s binders, has sort `expected`.
    fn expect(
        &self,
        arg: StaticTermId,
        expected: Sort<B>,
        context: &mut Vec<Sort<B>>,
    ) -> Result<(), SortError<B>> {
        let found = self.sort_under(arg, context)?;
        if found != expected {
            return Err(SortError::SortMismatch {
                term: arg,
                shown: self.display(arg, context.len()).to_string(),
                expected,
                found,
            });
        }
        Ok(())
    }
}
