use crate::KindError;

use super::{
    BaseKind, IndexKind, Kind, StatementSig, StaticSig, StaticTerm, StaticTermId, Statics, TypeSig,
};

impl<B: IndexKind, C: StaticSig<B>> Statics<B, C> {
    /// The kind of the locally closed `term`.
    /// Locally closed means that there are no `Bound(i)` variables without a
    /// corresponding enclosing binder.
    pub fn check_kind(&self, term: StaticTermId) -> Result<Kind<B>, KindError<B>> {
        self.kind_under(term, &mut Vec::new())
    }

    /// Checks that `sig` is well-formed: every guard and assert has kind
    /// `bool`, and every argument and result has kind `type` or `[type]`.
    /// Guards and arguments are checked under the quantifiers; asserts and
    /// results under the quantifiers and then the existentials.
    ///
    /// The signature must be in prenex form: no argument or result may
    /// contain a `∀`, `∃`, `⊃` or `∧` anywhere; those belong in the
    /// signature's own fields.
    pub fn check_sig(&self, sig: &TypeSig<B>) -> Result<(), KindError<B>> {
        self.check_sig_under(sig, &[])
    }

    /// Checks that `sig` and each of its block signatures are well-formed, as
    /// [`check_sig`](Self::check_sig) does. Each block is checked under the
    /// statement's quantifiers, then its own.
    ///
    /// Every quantifier of the statement must also occur in an argument or
    /// result type entry, unless it is [implicit](StatementSig::implicit).
    pub fn check_statement_sig(&self, sig: &StatementSig<B>) -> Result<(), KindError<B>> {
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
    fn check_quantifiers_used(&self, sig: &StatementSig<B>) -> Result<(), KindError<B>> {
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
                return Err(KindError::UnusedQuantifier {
                    index: i,
                    shown: self.display_sig(&sig.sig).to_string(),
                });
            }
        }
        Ok(())
    }

    /// [`check_sig`](Self::check_sig) with the binders `outer` around `sig`'s
    /// own: the last of `outer` is just outside `sig`'s first quantifier.
    fn check_sig_under(&self, sig: &TypeSig<B>, outer: &[Kind<B>]) -> Result<(), KindError<B>> {
        let context = &mut [outer, &sig.quantifiers].concat();
        for guard in &sig.guards {
            self.expect(*guard, BaseKind::Bool.into(), context)?;
        }
        for arg in &sig.args {
            self.expect_entry(*arg, context)?;
        }
        context.extend(sig.existentials.iter().copied());
        for assert in &sig.asserts {
            self.expect(*assert, BaseKind::Bool.into(), context)?;
        }
        for result in &sig.results {
            self.expect_entry(*result, context)?;
        }
        Ok(())
    }

    /// The kind of `term` under `context` of bound variables.
    /// The last entry is `Bound(0)`.
    fn kind_under(
        &self,
        term: StaticTermId,
        context: &mut Vec<Kind<B>>,
    ) -> Result<Kind<B>, KindError<B>> {
        match &*self.terms[term] {
            StaticTerm::Bound(i) => {
                let Some(index) = context.len().checked_sub(i + 1) else {
                    return Err(KindError::UnboundVar {
                        term,
                        index: *i,
                        depth: context.len(),
                    });
                };

                Ok(context[index])
            }
            StaticTerm::Free(var) => Ok(self.vars[*var].kind),
            StaticTerm::Lit(v) => Ok(v.kind().into()),
            StaticTerm::Constructor(constructor, args) => {
                let sig = constructor.signature();

                // Check that the arguments have the expected kinds
                if args.len() != sig.args.len() {
                    return Err(KindError::ArityMismatch {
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
                    self.expect(*item, Kind::Base(*element), context)?;
                }
                Ok(Kind::Seq(*element))
            }
            StaticTerm::Guard(prop, ty) | StaticTerm::Assert(prop, ty) => {
                self.expect(*prop, BaseKind::Bool.into(), context)?;
                self.expect(*ty, BaseKind::Type.into(), context)?;
                Ok(BaseKind::Type.into())
            }
            StaticTerm::Forall(kind, body) | StaticTerm::Exists(kind, body) => {
                context.push(*kind);
                let checked = self.expect(*body, BaseKind::Type.into(), context);
                context.pop();
                checked?;
                Ok(BaseKind::Type.into())
            }
        }
    }

    /// Checks that `entry`, an argument or result of a [`TypeSig`], has kind
    /// `type` (one value) or `[type]` (a list of values), and that it contains
    /// no binder or proposition.
    fn expect_entry(
        &self,
        entry: StaticTermId,
        context: &mut Vec<Kind<B>>,
    ) -> Result<(), KindError<B>> {
        let found = self.kind_under(entry, context)?;
        if !matches!(
            found,
            Kind::Base(BaseKind::Type) | Kind::Seq(BaseKind::Type)
        ) {
            return Err(KindError::KindMismatch {
                term: entry,
                shown: self.display(entry, context.len()).to_string(),
                expected: BaseKind::Type.into(),
                found,
            });
        }

        match self.find_binder(entry) {
            // The outermost binder found has no binder above it in `entry`,
            // so it is displayed under `context` alone.
            Some(binder) => Err(KindError::NotPrenex {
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

    /// Checks that `arg`, under all of `context`'s binders, has kind `expected`.
    fn expect(
        &self,
        arg: StaticTermId,
        expected: Kind<B>,
        context: &mut Vec<Kind<B>>,
    ) -> Result<(), KindError<B>> {
        let found = self.kind_under(arg, context)?;
        if found != expected {
            return Err(KindError::KindMismatch {
                term: arg,
                shown: self.display(arg, context.len()).to_string(),
                expected,
                found,
            });
        }
        Ok(())
    }
}
