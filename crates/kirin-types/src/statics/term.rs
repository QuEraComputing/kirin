use std::{
    fmt::{Debug, Display},
    hash::Hash,
};

use kirin_ir::{Arena, identifier};

use crate::BoolStaticCon;

/// What a dialect's kind must implement.
/// Often implemented for enums that compose multiple [`IndexKind`] variants.
pub trait IndexKind: Copy + Eq + Hash + Debug {
    /// The underlying data type that an index kind evaluates to
    /// e.g. `IntKindValue(i64)` for the `int` kind.
    type T: Clone + Eq + Hash + Debug;

    /// If we only have the `value`, retrieve the kind that it belongs to.
    fn kind_of(value: &Self::T) -> Self;

    /// How the kind is written, e.g. `int`.
    fn name(&self) -> &'static str;
}

/// The kind of a single static term. The statics are first-order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BaseKind<S> {
    /// `type`: the kind of types of dynamic terms.
    Type,
    /// `bool`: the kind of static propositions, e.g. guards.
    /// Separate variant from `Index` since some [`StaticTerm`] variants rely
    /// on it.
    Bool,
    /// An index kind contributed by a dialect, e.g. `int`.
    Index(S),
}

/// Automatically convert an [`IndexKind`] to a [`BaseKind`]
impl<S: IndexKind> From<S> for BaseKind<S> {
    fn from(base: S) -> Self {
        BaseKind::Index(base)
    }
}

/// The kind of a static term or variable: a base kind, or a list of terms
/// of one base kind. There are no lists of lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind<S> {
    /// One term of a base kind, e.g. `int`.
    Base(BaseKind<S>),
    /// A list, possibly empty, of terms of a base kind, e.g. `[type]`: the
    /// kind of a variable-length quantifier `∀τ̄:[type]`.
    Seq(BaseKind<S>),
}

impl<S> From<BaseKind<S>> for Kind<S> {
    fn from(base: BaseKind<S>) -> Self {
        Self::Base(base)
    }
}

/// Automatically convert an [`IndexKind`] to a [`Kind`]
impl<S: IndexKind> From<S> for Kind<S> {
    fn from(base: S) -> Self {
        Self::Base(BaseKind::Index(base))
    }
}

/// A dialect may compose many kinds, e.g. IntKind, FloatKind, etc.
/// When constraints combine multiple such kinds we need a way of extracting
/// the underlying values. This is provided by this trait.
pub trait Project<T> {
    fn project(&self) -> Option<&T>;
}

impl<T> Project<T> for T {
    fn project(&self) -> Option<&T> {
        Some(self)
    }
}

/// The underlying value of a [`BaseKind`]:
///   - a `bool` for [`BaseKind::Bool`],
///   - a value `V` for [`BaseKind::Index`]
///
/// [`BaseKind::Type`] has no underlying value
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KindValue<V> {
    Bool(bool),
    Index(V),
}

impl<V> KindValue<V> {
    /// The `T` this value holds, if it is a value of `T`'s kind.
    pub fn project<T>(&self) -> Option<&T>
    where
        V: Project<T>,
    {
        match self {
            KindValue::Index(value) => value.project(),
            KindValue::Bool(_) => None,
        }
    }

    /// The boolean this value is, if it is a `bool`.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            KindValue::Bool(b) => Some(*b),
            KindValue::Index(_) => None,
        }
    }

    /// The kind this value belongs to.
    pub fn kind<S: IndexKind<T = V>>(&self) -> BaseKind<S> {
        match self {
            KindValue::Bool(_) => BaseKind::Bool,
            KindValue::Index(value) => BaseKind::Index(S::kind_of(value)),
        }
    }
}

/// The constructor for a static term defined in the dialect.
///
/// An argument may be a list (e.g. `Tuple : ([type]) ⇒ type`), but the result
/// is always a single term.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StaticCon<S> {
    pub args: Vec<Kind<S>>,
    pub result: BaseKind<S>,
}

pub trait StaticSig<S: IndexKind>: Clone + PartialEq + Display {
    // API to define the static constructors in a dialect.
    fn signature(&self) -> StaticCon<S>;
    /// Evaluate a constructor when applied to `args`.
    /// Returns `None` if this constructor does not evaluate to a value
    /// (e.g. [`crate::IntStaticCon::IntOf`]).
    fn eval(&self, args: &[KindValue<S::T>]) -> Option<KindValue<S::T>>;
    /// Whether this constructor is a solver objective: e.g. minimize(x)
    fn is_solver_objective(&self) -> bool {
        false
    }
    /// This constructor as a boolean connective or equality, if it is one.
    /// It lets simplification read an equation inside a proposition, e.g. a
    /// `require` of `u = a` determines `u`.
    fn as_bool_con(&self) -> Option<&BoolStaticCon<S>> {
        None
    }
}

identifier! {
    /// A static term allocated in [`Statics::terms`].
    struct StaticTermId
}

identifier! {
    /// A free static variable allocated in [`Statics::vars`].
    struct StaticVarId
}

/// A free static variable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticVar<S> {
    /// The kind of the variable.
    pub kind: Kind<S>,
    /// A name for diagnostics, e.g. from an annotation or the SSA value the
    /// variable was introduced for.
    pub name: Option<String>,
}

/// Terms are kept in an `Arena` in `Statics` so they can be shared.
/// The derived `PartialEq` is shallow: it compares child ids, not the terms
/// they point to. Use [`Statics::term_eq`] to compare terms.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum StaticTerm<S: IndexKind, C> {
    /// A variable is either
    ///  - `Bound(i)`, a de Bruijn index: references the `i`-th innermost
    ///    binder around the variable, e.g. `Bound(0)` is the innermost.
    ///    Binders are [`StaticTerm::Forall`]/[`StaticTerm::Exists`] and the
    ///    quantifiers of a [`TypeSig`](crate::TypeSig).
    Bound(usize),
    ///  - `Free(x)`, a variable whose kind is recorded in [`Statics::vars`],
    ///    introduced by the type checker when it opens a binder, or by
    ///    whoever builds the term.
    Free(StaticVarId),
    /// A literal value: a `bool`, or a value of a dialect's base kind.
    Lit(KindValue<S::T>),
    /// A dialect's signature applied to its arguments.
    Constructor(C, Vec<StaticTermId>),
    /// `[x_1, …, x_n]`, a list of kind `[σ]` whose elements have base kind `σ`.
    /// The element kind is specified so that we can derive the kind of `[]`.
    Seq(BaseKind<S>, Vec<StaticTermId>),
    /// `B ⊃ T`: a guarded type, usable only where `B` holds.
    Guard(StaticTermId, StaticTermId),
    /// `B ∧ T`: an asserting type, whose values establish `B`.
    Assert(StaticTermId, StaticTermId),
    /// `∀a:σ. T`, binding `a` as `Bound(0)` in `T`.
    Forall(Kind<S>, StaticTermId),
    /// `∃a:σ. T`, binding `a` as `Bound(0)` in `T`.
    Exists(Kind<S>, StaticTermId),
}

/// The static terms of one program, and their free variables.
pub struct Statics<S: IndexKind, C> {
    pub terms: Arena<StaticTermId, StaticTerm<S, C>>,
    pub vars: Arena<StaticVarId, StaticVar<S>>,
}

impl<S: IndexKind, C> Default for Statics<S, C> {
    fn default() -> Self {
        Self {
            terms: Arena::default(),
            vars: Arena::default(),
        }
    }
}

impl<S: IndexKind, C> Statics<S, C> {
    pub fn alloc(&mut self, term: StaticTerm<S, C>) -> StaticTermId {
        self.terms.alloc(term)
    }

    /// A new free static variable of kind `kind`, with an optional name for
    /// diagnostics.
    pub fn fresh_var(&mut self, kind: Kind<S>, name: Option<String>) -> StaticVarId {
        self.vars.alloc(StaticVar { kind, name })
    }

    /// Whether the free static variable `var` occurs in `term`.
    pub fn mentions(&self, term: StaticTermId, var: StaticVarId) -> bool {
        use StaticTerm::*;
        match &*self.terms[term] {
            Free(x) => *x == var,
            Bound(_) | Lit(_) => false,
            Constructor(_, args) | Seq(_, args) => args.iter().any(|a| self.mentions(*a, var)),
            Guard(p, t) | Assert(p, t) => self.mentions(*p, var) || self.mentions(*t, var),
            Forall(_, body) | Exists(_, body) => self.mentions(*body, var),
        }
    }

    /// Whether the bound variable `index` occurs in `term`.
    pub(crate) fn mentions_bound(&self, term: StaticTermId, index: usize) -> bool {
        use StaticTerm::*;
        match &*self.terms[term] {
            Bound(i) => *i == index,
            Free(_) | Lit(_) => false,
            Constructor(_, args) | Seq(_, args) => {
                args.iter().any(|a| self.mentions_bound(*a, index))
            }
            Guard(p, t) | Assert(p, t) => {
                self.mentions_bound(*p, index) || self.mentions_bound(*t, index)
            }
            // under one more binder, the same variable is one further out
            Forall(_, body) | Exists(_, body) => self.mentions_bound(*body, index + 1),
        }
    }
}

impl<S: IndexKind, C: PartialEq> Statics<S, C> {
    /// Whether `a` and `b` are the same term, possibly stored at different ids.
    /// Bound variables are de Bruijn indices, so terms that differ only in the
    /// names of bound variables are identical: this is a plain structural
    /// comparison.
    pub fn term_eq(&self, a: StaticTermId, b: StaticTermId) -> bool {
        use StaticTerm::*;
        let all_eq = |xs: &[StaticTermId], ys: &[StaticTermId]| {
            xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| self.term_eq(*x, *y))
        };
        if a == b {
            return true;
        }
        match (&*self.terms[a], &*self.terms[b]) {
            (Bound(i), Bound(j)) => i == j,
            (Free(x), Free(y)) => x == y,
            (Lit(x), Lit(y)) => x == y,
            (Constructor(c, xs), Constructor(d, ys)) => c == d && all_eq(xs, ys),
            (Seq(s, xs), Seq(t, ys)) => s == t && all_eq(xs, ys),
            (Guard(p, t), Guard(q, u)) | (Assert(p, t), Assert(q, u)) => {
                self.term_eq(*p, *q) && self.term_eq(*t, *u)
            }
            (Forall(s, x), Forall(t, y)) | (Exists(s, x), Exists(t, y)) => {
                s == t && self.term_eq(*x, *y)
            }
            _ => false,
        }
    }
}

impl<S: IndexKind, C: StaticSig<S>> Statics<S, C> {
    /// The conjuncts of the proposition `prop`, left to right: `p ∧ q` splits
    /// into the conjuncts of `p`, then those of `q`, and any other
    /// proposition is its own single conjunct.
    pub(crate) fn conjuncts(&self, prop: StaticTermId) -> Vec<StaticTermId> {
        match &*self.terms[prop] {
            StaticTerm::Constructor(con, args)
                if matches!(con.as_bool_con(), Some(BoolStaticCon::And)) =>
            {
                args.iter().flat_map(|&arg| self.conjuncts(arg)).collect()
            }
            _ => vec![prop],
        }
    }

    /// Whether `prop` is headed by an objective constructor, like
    /// `minimize`: a request to the resolver, not a proposition to prove.
    pub(crate) fn is_objective(&self, prop: StaticTermId) -> bool {
        matches!(
            &*self.terms[prop],
            StaticTerm::Constructor(con, _) if con.is_solver_objective()
        )
    }

    /// The two sides of the proposition `prop`, if it is an equation `l = r`.
    pub(crate) fn as_equation(&self, prop: StaticTermId) -> Option<(StaticTermId, StaticTermId)> {
        let StaticTerm::Constructor(con, args) = &*self.terms[prop] else {
            return None;
        };
        match (con.as_bool_con()?, args.as_slice()) {
            (BoolStaticCon::Equal(_), &[lhs, rhs]) => Some((lhs, rhs)),
            _ => None,
        }
    }
}

impl<S: IndexKind, C: Clone> Statics<S, C> {
    /// Maps `term` and its children nodes with function `f`. Traversal of
    /// the nodes is done bottom-up, such that a node's children are mapped
    /// before the node itself.
    /// The function `f` is called with the following arguments:
    ///  * `self`: the `Statics` object to allocate any new terms.
    ///  * `term`: the original version of the current node being visited.
    ///    This is the same `term` as is `map_term`'s arguments
    ///  * `&rebuilt`: the version of the current node but with the children
    ///    already mapped by `f`.
    ///  * `depth`: The current depth from the starting node.
    pub(super) fn map_term<E>(
        &mut self,
        term: StaticTermId,
        depth: usize,
        f: &impl Fn(
            &mut Self,
            StaticTermId,
            &StaticTerm<S, C>,
            usize,
        ) -> Result<Option<StaticTermId>, E>,
    ) -> Result<StaticTermId, E> {
        use StaticTerm::*;
        let mut changed = false;
        let mut map = |statics: &mut Self, child: StaticTermId, depth: usize| {
            let mapped = statics.map_term(child, depth, f)?;
            changed |= mapped != child;
            Ok(mapped)
        };
        // Recursively apply `map_term` to the `term`'s children.
        // We take a copy of the node, so the recursive `&mut self` calls don't
        // overlap its borrow.
        let rebuilt = match (*self.terms[term]).clone() {
            leaf @ (Bound(_) | Free(_) | Lit(_)) => leaf,
            Constructor(c, args) => Constructor(
                c,
                args.into_iter()
                    .map(|arg| map(self, arg, depth))
                    .collect::<Result<_, _>>()?,
            ),
            Seq(kind, items) => Seq(
                kind,
                items
                    .into_iter()
                    .map(|item| map(self, item, depth))
                    .collect::<Result<_, _>>()?,
            ),
            Guard(p, t) => Guard(map(self, p, depth)?, map(self, t, depth)?),
            Assert(p, t) => Assert(map(self, p, depth)?, map(self, t, depth)?),
            Forall(kind, body) => Forall(kind, map(self, body, depth + 1)?),
            Exists(kind, body) => Exists(kind, map(self, body, depth + 1)?),
        };

        // Apply `f` to the node and return any changes made to the current node
        if let Some(replacement) = f(self, term, &rebuilt, depth)? {
            return Ok(replacement);
        }

        // If any changes were made to the children, return the rebuilt node
        Ok(if changed { self.alloc(rebuilt) } else { term })
    }
}
