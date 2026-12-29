use std::collections::HashMap;

use crate::KindError;

use super::{IndexKind, Kind, StaticSig, StaticTerm, StaticTermId, Statics};

impl<B: IndexKind, C: StaticSig<B>> Statics<B, C> {
    /// The kind of the locally closed `term`.
    /// Locally closed means that there are no `Bound(i)` variables without a
    /// corresponding enclosing binder.
    pub fn check_kind(&self, term: StaticTermId) -> Result<Kind<B>, KindError<B>> {
        KindChecker {
            statics: self,
            context: Vec::new(),
            kinds: HashMap::new(),
            pending: Vec::new(),
        }
        .check(term)
    }
}

/// What is left to do, on an explicit stack so that deep terms cannot
/// overflow the call stack.
enum Step<B> {
    /// Check a term that must have kind `expected`.
    Visit {
        term: StaticTermId,
        expected: Kind<B>,
    },
    /// Report that a term has the wrong kind. This waits below the term's
    /// children, so that an error inside the term is reported first.
    Mismatch {
        term: StaticTermId,
        expected: Kind<B>,
        found: Kind<B>,
    },
    /// Leave the innermost binder.
    Unbind,
}

/// The kind of each binder a term uses, `None` if there is no such binder.
type UsedKinds<B> = Vec<Option<Kind<B>>>;

/// One run of [`Statics::check_kind`], depth first and left to right.
struct KindChecker<'a, B: IndexKind, C> {
    statics: &'a Statics<B, C>,
    /// The kinds of the enclosing binders. The last entry is `Bound(0)`.
    context: Vec<Kind<B>>,
    /// The kinds of the visited terms, keyed by the term and the kinds of the
    /// binders it uses, the only ones that can affect its kind.
    kinds: HashMap<(StaticTermId, UsedKinds<B>), Kind<B>>,
    pending: Vec<Step<B>>,
}

impl<B: IndexKind, C: StaticSig<B>> KindChecker<'_, B, C> {
    fn check(mut self, root: StaticTermId) -> Result<Kind<B>, KindError<B>> {
        let kind = self.visit(root, None)?;
        while let Some(step) = self.pending.pop() {
            match step {
                Step::Visit { term, expected } => {
                    self.visit(term, Some(expected))?;
                }
                Step::Mismatch {
                    term,
                    expected,
                    found,
                } => {
                    return Err(KindError::KindMismatch {
                        term,
                        shown: self.shown(term),
                        expected,
                        found,
                    });
                }
                Step::Unbind => {
                    self.context.pop();
                }
            }
        }
        Ok(kind)
    }

    /// The kind `term` has if its children are well-kinded. Unless `term` was
    /// visited already, its children are left pending.
    fn visit(
        &mut self,
        term: StaticTermId,
        expected: Option<Kind<B>>,
    ) -> Result<Kind<B>, KindError<B>> {
        let used = self.statics.used_binders(term).iter();
        let key = (term, used.map(|index| self.binder(*index)).collect());
        let visited = self.kinds.get(&key).copied();

        // Where the steps for `term` start
        let first = self.pending.len();
        let found = match visited {
            Some(kind) => kind,
            None => self.expand(term)?,
        };
        if let Some(expected) = expected.filter(|expected| *expected != found) {
            self.pending.push(Step::Mismatch {
                term,
                expected,
                found,
            });
        }
        // Steps were pushed in the order they run, but the stack pops from
        // the end
        self.pending[first..].reverse();
        if visited.is_none() {
            self.kinds.insert(key, found);
        }
        Ok(found)
    }

    /// The kind of `term` going by its head alone, pushing the steps that
    /// check its children in the order they run.
    fn expand(&mut self, term: StaticTermId) -> Result<Kind<B>, KindError<B>> {
        let statics = self.statics;
        match statics.term(term) {
            StaticTerm::Bound(index) => self.binder(*index).ok_or(KindError::UnboundVar {
                term,
                index: *index,
                depth: self.context.len(),
            }),
            StaticTerm::Free(var) => Ok(statics.var(*var).kind),
            StaticTerm::Lit(value) => Ok(value.kind()),
            StaticTerm::Constructor(constructor, args) => {
                let sig = constructor.signature();
                if args.len() != sig.args.len() {
                    return Err(KindError::ArityMismatch {
                        term,
                        shown: self.shown(term),
                        expected: sig.args.len(),
                        found: args.len(),
                    });
                }
                for (arg, expected) in args.iter().zip(sig.args) {
                    self.expect(*arg, expected);
                }
                Ok(sig.result)
            }
            StaticTerm::Product(components) => {
                if components.len() < 2 {
                    return Err(KindError::ShortProduct {
                        term,
                        shown: self.shown(term),
                        found: components.len(),
                    });
                }
                for component in components {
                    self.expect(*component, Kind::Type);
                }
                Ok(Kind::Type)
            }
            StaticTerm::Function(args, result) => {
                for arg in args.iter().chain([result]) {
                    self.expect(*arg, Kind::Type);
                }
                Ok(Kind::Type)
            }
            StaticTerm::Guard(prop, ty) | StaticTerm::Assert(prop, ty) => {
                self.expect(*prop, Kind::Bool);
                self.expect(*ty, Kind::Type);
                Ok(Kind::Type)
            }
            StaticTerm::Forall(kind, body) | StaticTerm::Exists(kind, body) => {
                // The body is the only child, so it is visited next, under
                // this binder
                self.context.push(*kind);
                self.expect(*body, Kind::Type);
                self.pending.push(Step::Unbind);
                Ok(Kind::Type)
            }
        }
    }

    /// The kind of the binder `Bound(index)` refers to, if there is one.
    fn binder(&self, index: usize) -> Option<Kind<B>> {
        self.context.iter().rev().nth(index).copied()
    }

    fn expect(&mut self, term: StaticTermId, expected: Kind<B>) {
        self.pending.push(Step::Visit { term, expected });
    }

    fn shown(&self, term: StaticTermId) -> String {
        self.statics.display(term, self.context.len()).to_string()
    }
}
