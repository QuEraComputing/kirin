use std::collections::{HashMap, HashSet};

use crate::KindError;

use super::{
    BaseKind, FunctionSig, Implicit, IndexKind, Kind, StatementSig, StaticSig, StaticTerm,
    StaticTermId, Statics, TypeSig,
};

impl<B: IndexKind, C: StaticSig<B>> Statics<B, C> {
    /// The kind of the locally closed `term`.
    /// Locally closed means that there are no `Bound(i)` variables without a
    /// corresponding enclosing binder.
    pub fn check_kind(&self, term: StaticTermId) -> Result<Kind<B>, KindError<B>> {
        KindChecker::new(self, Vec::new()).check(term, None)
    }

    /// Checks that `sig` is well-formed: every guard and assert has kind
    /// `bool`, and every argument and result has kind `type` or `[type]`.
    /// Guards and arguments are checked under the quantifiers; asserts and
    /// results under the quantifiers and then the existentials.
    ///
    /// The signature must be in prenex form: no argument or result may
    /// contain a `∀`, `∃`, `⊃` or `∧` anywhere; those belong in the
    /// signature's own fields.
    ///
    /// Free variables are allowed, but no use instantiates them: all uses
    /// share them. [`close`](Self::close) turns them into quantifiers.
    pub fn check_sig(&self, sig: &TypeSig<B>) -> Result<(), KindError<B>> {
        self.check_sig_under(sig, &[])
    }

    /// Checks that `arg` can instantiate a quantifier or existential of kind
    /// `expected` in a [`TypeSig`]: it is locally closed, has that kind, and
    /// contains no `∀`, `∃`, `⊃` or `∧`, so that the signature stays in prenex
    /// form.
    ///
    /// A free variable passes. If it is solved later, its solution must be
    /// checked too.
    pub fn check_static_arg(
        &self,
        arg: StaticTermId,
        expected: Kind<B>,
    ) -> Result<(), KindError<B>> {
        let mut checker = KindChecker::new(self, Vec::new());
        checker.check(arg, Some(expected))?;
        checker.check_prenex(arg)
    }

    /// Checks that `sig` and each of its block signatures are well-formed, as
    /// [`check_sig`](Self::check_sig) does. Each block is checked under the
    /// statement's quantifiers, then its own. The implicit quantifiers are
    /// checked as [`check_function_sig`](Self::check_function_sig) does.
    ///
    /// This does not see the statement, so the caller must compare the number
    /// of entries and blocks, and each entry's kind, with the statement's
    /// fields.
    pub fn check_statement_sig(&self, sig: &StatementSig<B>) -> Result<(), KindError<B>> {
        self.check_sig(&sig.sig)?;
        for block in &sig.blocks {
            self.check_sig_under(block, &sig.sig.quantifiers)?;
        }
        self.check_implicit(&sig.sig, &sig.implicit)
    }

    /// Checks that `sig` is well-formed, as [`check_sig`](Self::check_sig)
    /// does, and that each implicit quantifier is one of its quantifiers and
    /// has a type of kind `type` that contains no `∀`, `∃`, `⊃` or `∧`.
    pub fn check_function_sig(&self, sig: &FunctionSig<B>) -> Result<(), KindError<B>> {
        self.check_sig(&sig.sig)?;
        self.check_implicit(&sig.sig, &sig.implicit)
    }

    /// Checks the `implicit` quantifiers of `sig`.
    fn check_implicit(&self, sig: &TypeSig<B>, implicit: &[Implicit]) -> Result<(), KindError<B>> {
        let mut checker = KindChecker::new(self, sig.quantifiers.clone());
        for Implicit { quantifier, ty } in implicit {
            if *quantifier >= sig.quantifiers.len() {
                return Err(KindError::UnknownQuantifier {
                    quantifier: *quantifier,
                    count: sig.quantifiers.len(),
                });
            }
            checker.check(*ty, Some(BaseKind::Type.into()))?;
            checker.check_prenex(*ty)?;
        }
        Ok(())
    }

    /// [`check_sig`](Self::check_sig) with the binders `outer` around `sig`'s
    /// own: the last of `outer` is just outside `sig`'s first quantifier.
    fn check_sig_under(&self, sig: &TypeSig<B>, outer: &[Kind<B>]) -> Result<(), KindError<B>> {
        let mut checker = KindChecker::new(self, [outer, &sig.quantifiers].concat());
        for guard in &sig.guards {
            checker.check(*guard, Some(BaseKind::Bool.into()))?;
        }
        for arg in &sig.args {
            checker.check_entry(*arg)?;
        }
        checker.context.extend(sig.existentials.iter().copied());
        for assert in &sig.asserts {
            checker.check(*assert, Some(BaseKind::Bool.into()))?;
        }
        for result in &sig.results {
            checker.check_entry(*result)?;
        }
        Ok(())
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

/// Checks terms under the same enclosing binders, each depth first and left to
/// right. It is dropped after the first error.
struct KindChecker<'a, B: IndexKind, C> {
    statics: &'a Statics<B, C>,
    /// The kinds of the enclosing binders. The last entry is `Bound(0)`.
    context: Vec<Kind<B>>,
    /// The kinds of the visited terms, keyed by the term and the kinds of the
    /// binders it uses, the only ones that can affect its kind.
    kinds: HashMap<(StaticTermId, UsedKinds<B>), Kind<B>>,
    pending: Vec<Step<B>>,
}

impl<'a, B: IndexKind, C: StaticSig<B>> KindChecker<'a, B, C> {
    fn new(statics: &'a Statics<B, C>, context: Vec<Kind<B>>) -> Self {
        Self {
            statics,
            context,
            kinds: HashMap::new(),
            pending: Vec::new(),
        }
    }

    /// Checks `root` and returns its kind, which must be `expected` if given.
    fn check(
        &mut self,
        root: StaticTermId,
        expected: Option<Kind<B>>,
    ) -> Result<Kind<B>, KindError<B>> {
        let kind = self.visit(root, expected)?;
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

    /// Checks that `entry`, an argument or result of a [`TypeSig`], has kind
    /// `type` (one value) or `[type]` (a list of values), and that it contains
    /// no binder or proposition.
    fn check_entry(&mut self, entry: StaticTermId) -> Result<(), KindError<B>> {
        let found = self.check(entry, None)?;
        if !matches!(
            found,
            Kind::Base(BaseKind::Type) | Kind::Seq(BaseKind::Type)
        ) {
            return Err(KindError::KindMismatch {
                term: entry,
                shown: self.shown(entry),
                expected: match found {
                    Kind::Base(_) => Kind::Base(BaseKind::Type),
                    Kind::Seq(_) => Kind::Seq(BaseKind::Type),
                },
                found,
            });
        }

        self.check_prenex(entry)
    }

    /// Checks that `term` contains no `∀`, `∃`, `⊃` or `∧`.
    fn check_prenex(&self, term: StaticTermId) -> Result<(), KindError<B>> {
        match self.find_binder(term) {
            // No binder encloses the one found within `term`, so it is
            // displayed under `context` alone.
            Some(binder) => Err(KindError::NotPrenex {
                term: binder,
                shown: self.shown(binder),
            }),
            None => Ok(()),
        }
    }

    /// The first `∀`, `∃`, `⊃` or `∧` in `term`, depth first and left to
    /// right. Nothing inside one is searched.
    fn find_binder(&self, term: StaticTermId) -> Option<StaticTermId> {
        use StaticTerm::*;
        let mut pending = vec![term];
        let mut visited = HashSet::new();
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            match self.statics.term(id) {
                Forall(..) | Exists(..) | Guard(..) | Assert(..) => return Some(id),
                Bound(_) | Free(_) | Lit(_) => {}
                Constructor(_, args) | Seq(_, args) => pending.extend(args.iter().rev()),
            }
        }
        None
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
            StaticTerm::Lit(value) => Ok(value.kind().into()),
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
                Ok(sig.result.into())
            }
            StaticTerm::Seq(element, items) => {
                for item in items {
                    self.expect(*item, Kind::Base(*element));
                }
                Ok(Kind::Seq(*element))
            }
            StaticTerm::Guard(prop, ty) | StaticTerm::Assert(prop, ty) => {
                self.expect(*prop, BaseKind::Bool.into());
                self.expect(*ty, BaseKind::Type.into());
                Ok(BaseKind::Type.into())
            }
            StaticTerm::Forall(kind, body) | StaticTerm::Exists(kind, body) => {
                // The body is the only child, so it is visited next, under
                // this binder
                self.context.push(*kind);
                self.expect(*body, BaseKind::Type.into());
                self.pending.push(Step::Unbind);
                Ok(BaseKind::Type.into())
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
