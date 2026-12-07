use kirin::prelude::*;

/// A binary sum of compile-time values (or types), so one [`Constant`] can hold
/// either.
///
/// For example, `Constant<Either<ArithValue, bool>, Either<ArithType, BoolType>>`
/// parses both of
///
/// ```text
/// %n = constant 3 -> i64;
/// %flag = constant true -> bool;
/// ```
///
/// Prints as the inner value. Parsing tries `A` first and then `B`, so text
/// that both parse becomes [`Either::Left`]. Pick sides whose text doesn't
/// overlap, or a `Right` value won't round-trip.
///
/// Nest for more than two sides: `Either<A, Either<B, C>>`. Prefer a named
/// language enum when the sum is domain-specific rather than a binary glue.
///
/// Lives in the constant crate because it exists to feed `Constant`'s value
/// parameter (and needs parse/print). It is not a dialect statement.
///
/// [`Constant`]: crate::Constant
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Either<A, B> {
    /// A value of the first type.
    Left(A),
    /// A value of the second type.
    Right(B),
}

impl<A, B, TA, TB> Typeof<Either<TA, TB>> for Either<A, B>
where
    A: Typeof<TA>,
    B: Typeof<TB>,
{
    fn type_of(&self) -> Either<TA, TB> {
        match self {
            Self::Left(value) => Either::Left(value.type_of()),
            Self::Right(value) => Either::Right(value.type_of()),
        }
    }
}

impl<A: Placeholder, B: CompileTimeValue> Placeholder for Either<A, B> {
    fn placeholder() -> Self {
        Self::Left(A::placeholder())
    }
}

impl<A: std::fmt::Display, B: std::fmt::Display> std::fmt::Display for Either<A, B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Left(value) => value.fmt(f),
            Self::Right(value) => value.fmt(f),
        }
    }
}

impl<A: PrettyPrint, B: PrettyPrint> PrettyPrint for Either<A, B> {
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

impl<A: Clone, B: Clone> DirectlyParsable for Either<A, B> {}

impl<'t, A, B> HasParser<'t> for Either<A, B>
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
