use std::{
    fmt::{Debug, Display},
    hash::Hash,
};

use kirin_ir::{Arena, identifier};

/// What a dialect's kind must implement.
/// Often implemented for enums that compose multiple [`IndexKind`] variants.
pub trait IndexKind: Copy + Eq + Hash + Debug {
    /// The underlying data type that an index kind evaluates to
    /// e.g. [`IntKindT`](crate::IntKindT) for the `int` kind.
    type T: Clone + Eq + Hash + Debug + Display;

    /// If we only have the `value`, retrieve the kind that it belongs to.
    fn kind_of(value: &Self::T) -> Self;

    /// How the kind is written, e.g. `int`.
    fn name(&self) -> &'static str;
}

/// The statics are first-order: every kind is a base kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind<S> {
    /// `type`: the kind of types of dynamic terms.
    Type,
    /// `bool`: the kind of static propositions, e.g. guards.
    /// Separate variant from `Index` since some [`StaticTerm`] variants rely
    /// on it.
    Bool,
    /// An index kind contributed by a dialect, e.g. `int`.
    Index(S),
}

/// Automtically convert an [`IndexKind`] to a [`Kind`]
impl<S: IndexKind> From<S> for Kind<S> {
    fn from(base: S) -> Self {
        Kind::Index(base)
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

/// The underlying value of a [`Kind`]:
///   - a `bool` for [`Kind::Bool`],
///   - a value `V` for [`Kind::Index`]
///
/// [`Kind::Type`] has no underlying value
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
    pub fn kind<S: IndexKind<T = V>>(&self) -> Kind<S> {
        match self {
            KindValue::Bool(_) => Kind::Bool,
            KindValue::Index(value) => Kind::Index(S::kind_of(value)),
        }
    }
}

/// The constructor for a static term defined in the dialect.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StaticCon<S> {
    pub args: Vec<Kind<S>>,
    pub result: Kind<S>,
}

pub trait StaticSig<S: IndexKind>: Clone + PartialEq + Display {
    /// The kinds of the constructor's arguments and of its result.
    fn signature(&self) -> StaticCon<S>;
    /// Evaluate a constructor when applied to `args`.
    /// Returns `None` if this constructor does not evaluate to a value
    /// (e.g. [`crate::IntStaticCon::IntOf`]) or `args`
    /// don't match its signature in number or kind.
    fn eval(&self, args: &[KindValue<S::T>]) -> Option<KindValue<S::T>>;
}

identifier! {
    /// A static term allocated in [`Statics::alloc`].
    struct StaticTermId
}

identifier! {
    /// A free static variable allocated by [`Statics::fresh_var`].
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
    ///    quantifiers of a statement's signature.
    Bound(usize),
    ///  - `Free(x)`, a variable whose kind is recorded in [`Statics::var`],
    ///    introduced by the dynamics' static binders or by whoever builds the term.
    Free(StaticVarId),
    /// A literal value: a `bool`, or a value of a dialect's base kind.
    Lit(KindValue<S::T>),
    /// A dialect's signature applied to its arguments.
    Constructor(C, Vec<StaticTermId>),
    /// `T_1 * … * T_n` with `n ≥ 2`, of kind `type`.
    Product(Vec<StaticTermId>),
    /// `(T_1, …, T_n) → T`, of kind `type`.
    Function(Vec<StaticTermId>, StaticTermId),
    /// `B ⊃ T`: a guarded type, usable only where `B` holds.
    Guard(StaticTermId, StaticTermId),
    /// `B ∧ T`: an asserting type, whose values establish `B`.
    Assert(StaticTermId, StaticTermId),
    /// `∀a:σ. T`, binding `a` as `Bound(0)` in `T`.
    Forall(Kind<S>, StaticTermId),
    /// `∃a:σ. T`, binding `a` as `Bound(0)` in `T`.
    Exists(Kind<S>, StaticTermId),
}

impl<S: IndexKind, C> StaticTerm<S, C> {
    pub(crate) fn children(&self) -> impl Iterator<Item = StaticTermId> + '_ {
        let (children, last): (&[_], _) = match self {
            Self::Bound(_) | Self::Free(_) | Self::Lit(_) => (&[], None),
            Self::Constructor(_, args) | Self::Product(args) => (args, None),
            Self::Function(args, result) => (args, Some(*result)),
            Self::Guard(prop, ty) | Self::Assert(prop, ty) => {
                (std::slice::from_ref(prop), Some(*ty))
            }
            Self::Forall(_, body) | Self::Exists(_, body) => (std::slice::from_ref(body), None),
        };
        children.iter().copied().chain(last)
    }

    /// The direct children, left to right.
    fn children_mut(&mut self) -> impl DoubleEndedIterator<Item = &mut StaticTermId> {
        use StaticTerm::*;
        let (init, last) = match self {
            Bound(_) | Free(_) | Lit(_) => (&mut [][..], None),
            Constructor(_, args) | Product(args) => (&mut args[..], None),
            Function(args, result) => (&mut args[..], Some(result)),
            Guard(p, t) | Assert(p, t) => (std::slice::from_mut(p), Some(t)),
            Forall(_, body) | Exists(_, body) => (&mut [][..], Some(body)),
        };
        init.iter_mut().chain(last)
    }
}

struct TermInfo<S: IndexKind, C> {
    term: StaticTerm<S, C>,
    /// The enclosing binders the term refers to, as sorted de Bruijn indices
    /// seen from the term's root.
    used_binders: Vec<usize>,
}

/// The static terms of one program, and their free variables.
pub struct Statics<S: IndexKind, C> {
    terms: Arena<StaticTermId, TermInfo<S, C>>,
    vars: Arena<StaticVarId, StaticVar<S>>,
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
    /// Allocate an immutable term. Its children and any free variable it
    /// references must already exist in these statics.
    ///
    /// # Panics
    ///
    /// Panics if a referenced id is absent.
    pub fn alloc(&mut self, term: StaticTerm<S, C>) -> StaticTermId {
        let used_binders = match &term {
            StaticTerm::Bound(index) => vec![*index],
            StaticTerm::Free(var) => {
                self.var(*var);
                Vec::new()
            }
            StaticTerm::Forall(_, body) | StaticTerm::Exists(_, body) => {
                // The body's `Bound(0)` is bound here
                self.used_binders(*body)
                    .iter()
                    .filter_map(|index| index.checked_sub(1))
                    .collect()
            }
            _ => {
                let mut used: Vec<usize> = term
                    .children()
                    .flat_map(|child| self.used_binders(child))
                    .copied()
                    .collect();
                used.sort_unstable();
                used.dedup();
                used
            }
        };
        self.terms.alloc(TermInfo { term, used_binders })
    }

    /// The term stored at `id`.
    pub fn term(&self, id: StaticTermId) -> &StaticTerm<S, C> {
        &self.terms[id].term
    }

    /// The free variable stored at `id`.
    pub fn var(&self, id: StaticVarId) -> &StaticVar<S> {
        &self.vars[id]
    }

    pub(super) fn used_binders(&self, id: StaticTermId) -> &[usize] {
        &self.terms[id].used_binders
    }

    /// A new free variable of kind `kind`, with an optional name for
    /// diagnostics.
    pub fn fresh_var(&mut self, kind: Kind<S>, name: Option<String>) -> StaticVarId {
        self.vars.alloc(StaticVar { kind, name })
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
        // What is left to do is kept on explicit stacks rather than the call
        // stack, so that deep terms cannot overflow it.
        let mut pending = vec![Step::Visit { term, depth }];
        // The nodes whose children are being mapped, innermost last
        let mut open = Vec::new();
        // The mapped terms that their parent has not picked up yet
        let mut mapped = Vec::new();

        while let Some(step) = pending.pop() {
            match step {
                Step::Visit { term, depth } => {
                    let mut node = self.term(term).clone();
                    let child_depth = match node {
                        StaticTerm::Forall(..) | StaticTerm::Exists(..) => depth + 1,
                        _ => depth,
                    };
                    pending.push(Step::Rebuild);
                    // The stack pops from the end, so the first child goes last
                    pending.extend(node.children_mut().rev().map(|child| Step::Visit {
                        term: *child,
                        depth: child_depth,
                    }));
                    open.push((term, node, depth));
                }
                Step::Rebuild => {
                    let (term, mut node, depth) =
                        open.pop().expect("every `Rebuild` has an open node");
                    let mut changed = false;
                    // The last child was mapped last
                    for child in node.children_mut().rev() {
                        let new = mapped.pop().expect("every child was mapped");
                        changed |= new != *child;
                        *child = new;
                    }
                    // Apply `f` to the node. If it makes no change, keep the
                    // rebuilt node only if any of its children changed.
                    mapped.push(match f(self, term, &node, depth)? {
                        Some(replacement) => replacement,
                        None if changed => self.alloc(node),
                        None => term,
                    });
                }
            }
        }
        Ok(mapped.pop().expect("the root was mapped"))
    }
}

/// What [`Statics::map_term`] has left to do.
enum Step {
    /// Map a term found under `depth` binders.
    Visit { term: StaticTermId, depth: usize },
    /// Rebuild the innermost open node from its mapped children.
    Rebuild,
}
