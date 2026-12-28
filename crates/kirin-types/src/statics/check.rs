use std::collections::HashMap;

use crate::KindError;

use super::{IndexKind, Kind, StaticSig, StaticTerm, StaticTermId, Statics};

// Key each term by the context suffix that can affect its kind.
type KindCache<B> = HashMap<(StaticTermId, Vec<Kind<B>>), Kind<B>>;

impl<B: IndexKind, C: StaticSig<B>> Statics<B, C> {
    /// The kind of the locally closed `term`.
    /// Locally closed means that there are no `Bound(i)` variables without a
    /// corresponding enclosing binder.
    pub fn check_kind(&self, term: StaticTermId) -> Result<Kind<B>, KindError<B>> {
        self.kind_under(term, &mut Vec::new(), &mut HashMap::new())
    }

    /// The kind of `term` under `context` of bound variables.
    /// The last entry is `Bound(0)`.
    fn kind_under(
        &self,
        term: StaticTermId,
        context: &mut Vec<Kind<B>>,
        cache: &mut KindCache<B>,
    ) -> Result<Kind<B>, KindError<B>> {
        let start = context.len().saturating_sub(self.required_depth(term));
        let key = (term, context[start..].to_vec());
        if let Some(kind) = cache.get(&key) {
            return Ok(*kind);
        }

        let kind = match self.term(term) {
            StaticTerm::Bound(i) => {
                let Some(index) = context
                    .len()
                    .checked_sub(1)
                    .and_then(|last| last.checked_sub(*i))
                else {
                    return Err(KindError::UnboundVar {
                        term,
                        index: *i,
                        depth: context.len(),
                    });
                };

                context[index]
            }
            StaticTerm::Free(var) => self.var(*var).kind,
            StaticTerm::Lit(v) => v.kind(),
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
                    self.expect(*arg, *expected, context, cache)?;
                }
                sig.result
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
                    self.expect(*component, Kind::Type, context, cache)?;
                }
                Kind::Type
            }
            StaticTerm::Function(args, result) => {
                for arg in args.iter().chain([result]) {
                    self.expect(*arg, Kind::Type, context, cache)?;
                }
                Kind::Type
            }
            StaticTerm::Guard(prop, ty) | StaticTerm::Assert(prop, ty) => {
                self.expect(*prop, Kind::Bool, context, cache)?;
                self.expect(*ty, Kind::Type, context, cache)?;
                Kind::Type
            }
            StaticTerm::Forall(kind, body) | StaticTerm::Exists(kind, body) => {
                context.push(*kind);
                let checked = self.expect(*body, Kind::Type, context, cache);
                context.pop();
                checked?;
                Kind::Type
            }
        };
        cache.insert(key, kind);
        Ok(kind)
    }

    /// Checks that `arg`, under all of `context`'s binders, has kind `expected`.
    fn expect(
        &self,
        arg: StaticTermId,
        expected: Kind<B>,
        context: &mut Vec<Kind<B>>,
        cache: &mut KindCache<B>,
    ) -> Result<(), KindError<B>> {
        let found = self.kind_under(arg, context, cache)?;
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
