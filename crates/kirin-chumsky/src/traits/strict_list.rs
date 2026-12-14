use super::{BoxedParser, HasParser, OptionalField, ParseField, TokenInput};
use chumsky::prelude::*;
use kirin_lexer::Token;

/// A comma-separated list without a trailing comma. Use
/// `#[chumsky(with = StrictList)]` on a `Vec<T>` for zero or more elements,
/// or an `Option<Vec<T>>` in an optional section to require at least one
/// element whenever the section is present.
pub struct StrictList;

impl<'t, T: HasParser<'t>> ParseField<'t, Vec<T>> for StrictList
where
    T::Output: 't,
{
    type Parsed = Vec<T::Output>;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        T::parser()
            .separated_by(just(Token::Comma))
            .collect()
            .boxed()
    }
}

impl<'t, T: HasParser<'t>> ParseField<'t, Option<Vec<T>>> for StrictList
where
    T::Output: 't,
{
    type Parsed = Option<Vec<T::Output>>;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        T::parser()
            .separated_by(just(Token::Comma))
            .at_least(1)
            .collect()
            .map(Some)
            .boxed()
    }
}

impl<'t, T: HasParser<'t>> OptionalField<'t, Option<Vec<T>>> for StrictList
where
    T::Output: 't,
{
    fn absent() -> Self::Parsed {
        None
    }
}
