//! How a statement goes into a language that holds it, possibly several
//! `#[wraps]` variants down, and a statement's kind into the language's kind:
//! [`Embed`], and the routes the derives generate for it ([`Wraps`], [`At`],
//! [`Via`], [`DirectFrom`]). Only [`Embed`] is re-exported at the crate root;
//! the routes are inferred, never written.

/// The statement `Self` goes into the language `L`, reached by `Route`.
/// `stmt.embed()` builds the value of `L` holding `stmt`:
/// `L::Tuple(Tuple::NewTuple(stmt))` for a language `L` holding the dialect
/// `Tuple`, which holds the statement `NewTuple`.
///
/// There are two kinds of route, so each statement a language holds once
/// has one:
/// - [`DirectFrom`]: `L: From<Self>`, the statement itself or one
///   `#[wraps]` variant down. A bound `L: From<Arith<L::Type>>` gives this
///   route.
/// - [`Via`]: two or more variants down, through [`Wraps`].
///
/// `Route` is left for the compiler to infer. When `L` holds `Self` by
/// several routes, as a language holding both `Lexical` and `Lexical`'s
/// `Return` does, or one wrapping `Tuple` with
/// `#[wraps(lift_project_from(NewTuple<..>))]` does for `NewTuple`, the call
/// is ambiguous. A hand-written `impl From<Return<..>> for L` on a language
/// wrapping `Lexical` is such a second route too; derived builders and rules
/// reach `Return` through `Lexical` without it.
///
/// Kinds go in the same way. The `Dialect` derive gives a language's
/// [`StatementEquivalence::Kind`](crate::StatementEquivalence::Kind) the same
/// [`Wraps`] impls for the kinds of its `#[wraps]` variants, so
/// `ArithKind::Add.embed()` builds `L`'s kind holding it, and a rule generic
/// over `L` names the kind with a bound `ArithKind: Embed<L::Kind, R>`. One
/// level down, a kind goes in through an `Embed` impl at [`At`] rather than
/// `From`, so kinds have no `From` impls.
///
/// It is implemented on the statement rather than the language so that, in
/// a call whose statement type is still unknown, the compiler waits for the
/// argument before choosing an impl: a generic language missing its bound
/// then gets this trait's message, not a type mismatch through
/// `From<T> for T`.
#[diagnostic::on_unimplemented(
    message = "the language `{L}` does not hold the statement `{Self}`",
    note = "a language holds `{Self}` by wrapping it, or a dialect containing it, in a \
            `#[wraps]` variant; a generic language is bounded by `From<..>` or \
            `{Self}: Embed<{L}, R>`"
)]
pub trait Embed<L, Route> {
    fn embed(self) -> L;
}

/// `Self` holds the statement `Stmt` one or more `#[wraps]` variants down,
/// reached by `Route`. The `Dialect` and `LiftProject` derives implement it
/// next to each `From<Inner>` they derive for a wrapping variant or struct:
/// at [`At`] for the wrapped type `Inner`, and [`Via`] for what `Inner`
/// holds in turn. It never holds `Self`, so it gives the routes
/// [`DirectFrom`] does not. The `Dialect` derive also implements it, at
/// [`At`] and [`Via`], for a language's kind, holding the kinds of the
/// wrapped types.
pub trait Wraps<Stmt, Route> {
    fn wrap(stmt: Stmt) -> Self;
}

/// The [`Embed`] route through `From`.
pub struct DirectFrom;

/// The [`Wraps`] route to the type the `VARIANT`th variant of an enum wraps;
/// a `#[wraps]` struct is variant 0. It is also the [`Embed`] route of a kind
/// into the kind of the language wrapping its statements.
pub struct At<const VARIANT: usize>;

/// The route through the `VARIANT`th variant of an enum, or a `#[wraps]`
/// struct, then `Route`, a [`Wraps`] route inside the type it wraps.
pub struct Via<const VARIANT: usize, Route>(core::marker::PhantomData<Route>);

impl<Stmt, L: From<Stmt>> Embed<L, DirectFrom> for Stmt {
    fn embed(self) -> L {
        L::from(self)
    }
}

impl<Stmt, L, Route, const VARIANT: usize> Embed<L, Via<VARIANT, Route>> for Stmt
where
    L: Wraps<Stmt, Via<VARIANT, Route>>,
{
    fn embed(self) -> L {
        L::wrap(self)
    }
}
