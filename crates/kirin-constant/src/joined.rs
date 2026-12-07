use kirin::prelude::*;

/// A compile-time value of one of two value types, so one [`Constant`]
/// statement holds constants of both.
///
/// For example, `Constant<Joined<ArithValue, bool>, Ty>` parses both of
///
/// ```text
/// %n = constant 3 -> i64;
/// %flag = constant true -> bool;
/// ```
///
/// A joined value prints as its inner value. Parsing tries `A` first and then
/// `B`, so text that both parse becomes [`Joined::Left`]. Pick value types
/// whose text doesn't overlap, or a `Right` value won't round-trip. Nest
/// joins, as in `Joined<A, Joined<B, C>>`, for more than two value types.
///
/// Each value type gives its own type in the language's type `Ty`, through
/// `Typeof<Ty>`.
///
/// [`Constant`]: crate::Constant
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Joined<A, B> {
    /// A value of the first type.
    Left(A),
    /// A value of the second type.
    Right(B),
}

impl<A, B, Ty> Typeof<Ty> for Joined<A, B>
where
    A: Typeof<Ty>,
    B: Typeof<Ty>,
{
    fn type_of(&self) -> Ty {
        match self {
            Self::Left(value) => value.type_of(),
            Self::Right(value) => value.type_of(),
        }
    }
}

impl<A: std::fmt::Display, B: std::fmt::Display> std::fmt::Display for Joined<A, B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Left(value) => value.fmt(f),
            Self::Right(value) => value.fmt(f),
        }
    }
}

impl<A: PrettyPrint, B: PrettyPrint> PrettyPrint for Joined<A, B> {
    fn namespaced_pretty_print<'a, L: Dialect + PrettyPrint>(
        &self,
        doc: &'a Document<'a, L>,
        namespace: &[&str],
    ) -> ArenaDoc<'a>
    where
        L::Type: std::fmt::Display,
    {
        match self {
            Self::Left(value) => value.namespaced_pretty_print(doc, namespace),
            Self::Right(value) => value.namespaced_pretty_print(doc, namespace),
        }
    }
}

impl<A: Clone, B: Clone> DirectlyParsable for Joined<A, B> {}

impl<'t, A, B> HasParser<'t> for Joined<A, B>
where
    A: HasParser<'t, Output = A> + Clone + PartialEq + 't,
    B: HasParser<'t, Output = B> + Clone + PartialEq + 't,
{
    type Output = Self;

    fn parser<I>() -> BoxedParser<'t, I, Self::Output>
    where
        I: TokenInput<'t>,
    {
        A::parser()
            .map(Self::Left)
            .or(B::parser().map(Self::Right))
            .boxed()
    }
}
