use crate::KindError;

use super::{IndexKind, Kind, StaticSig, StaticTerm, StaticTermId, Statics};

impl<S: IndexKind, C: StaticSig<S>> Statics<S, C> {
    /// Folds constants in `term`: traverses `term` bottom-up, every
    /// constructor application whose arguments are all literals is replaced
    /// by the literal it evaluates to, if its [`StaticSig::eval`] gives one.
    /// A list is not a literal, so a constructor that takes one is never
    /// folded, but the items of the list are.
    ///
    /// Fails if a constructor applied to literals has the wrong argument
    /// count or kinds, or if its evaluated result has the wrong kind. Other
    /// constructors are not checked, so success does not mean that `term` is
    /// well-kinded: use [`check_kind`](Self::check_kind) for that.
    pub fn reduce(&mut self, term: StaticTermId) -> Result<StaticTermId, KindError<S>> {
        self.map_term(term, 0, &|statics, original, node, depth| {
            statics.reduce_constructor(original, node, depth)
        })
    }

    /// Reduces any [`StaticTerm::Constructor`] to the value it evaluates to
    /// if all its args are [`StaticTerm::Lit`].
    fn reduce_constructor(
        &mut self,
        term: StaticTermId,
        node: &StaticTerm<S, C>,
        depth: usize,
    ) -> Result<Option<StaticTermId>, KindError<S>> {
        let StaticTerm::Constructor(con, args) = node else {
            return Ok(None);
        };

        // Get the values of the literal args
        let Some(values) = args
            .iter()
            .map(|arg| match self.term(*arg) {
                StaticTerm::Lit(value) => Some(value.clone()),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
        else {
            // return early if one of the args was not a `Lit`
            return Ok(None);
        };

        // Number of arguments must match the signature's
        let sig = con.signature();
        if values.len() != sig.args.len() {
            return Err(KindError::ArityMismatch {
                term,
                shown: self.display(term, depth).to_string(),
                expected: sig.args.len(),
                found: values.len(),
            });
        }

        for ((&arg, value), expected) in args.iter().zip(&values).zip(sig.args) {
            let found = Kind::Base(value.kind());
            if found != expected {
                return Err(KindError::KindMismatch {
                    term: arg,
                    shown: self.display(arg, depth).to_string(),
                    expected,
                    found,
                });
            }
        }

        let Some(value) = con.eval(&values) else {
            // Some constructors do not evaluate
            return Ok(None);
        };

        // The result value's kind must match the signature's
        let found = value.kind();
        if found != sig.result {
            return Err(KindError::EvalKind {
                term,
                shown: self.display(term, depth).to_string(),
                expected: sig.result,
                found,
            });
        }

        Ok(Some(self.alloc(StaticTerm::Lit(value))))
    }
}
