use crate::KindError;

use super::{IndexKind, Kind, StaticSig, StaticTerm, StaticTermId, Statics};

impl<B: IndexKind, C: StaticSig<B>> Statics<B, C> {
    /// The kind of the locally closed `term`.
    /// Locally closed means that there are no `Bound(i)` variables without a
    /// corresponding enclosing binder.
    pub fn check_kind(&self, term: StaticTermId) -> Result<Kind<B>, KindError<B>> {
        self.kind_under(term, &mut Vec::new())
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
            StaticTerm::Lit(v) => Ok(v.kind()),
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
                Ok(sig.result)
            }
            StaticTerm::Product(components) => {
                if components.len() < 2 {
                    return Err(KindError::ShortProduct {
                        term,
                        shown: self.display(term, context.len()).to_string(),
                        found: components.len(),
                    });
                }
                for component in components {
                    self.expect(*component, Kind::Type, context)?;
                }
                Ok(Kind::Type)
            }
            StaticTerm::Function(args, result) => {
                for arg in args.iter().chain([result]) {
                    self.expect(*arg, Kind::Type, context)?;
                }
                Ok(Kind::Type)
            }
            StaticTerm::Guard(prop, ty) | StaticTerm::Assert(prop, ty) => {
                self.expect(*prop, Kind::Bool, context)?;
                self.expect(*ty, Kind::Type, context)?;
                Ok(Kind::Type)
            }
            StaticTerm::Forall(kind, body) | StaticTerm::Exists(kind, body) => {
                context.push(*kind);
                let checked = self.expect(*body, Kind::Type, context);
                context.pop();
                checked?;
                Ok(Kind::Type)
            }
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
