use super::{BoxedParser, HasParser, OptionalField, ParseField, TokenInput};
use chumsky::prelude::*;
use kirin_lexer::Token;

/// A comma-separated list of at least `MIN` elements, without a trailing
/// comma. Use `#[chumsky(with = StrictList)]` on a `Vec<T>` for zero or more
/// elements, or `#[chumsky(with = StrictList::<1>)]` for one or more. In an
/// optional section, an absent list is empty and a present one still needs
/// `MIN` elements.
pub struct StrictList<const MIN: usize = 0>;

impl<'t, T: HasParser<'t>, const MIN: usize> ParseField<'t, Vec<T>> for StrictList<MIN>
where
    T::Output: 't,
{
    type Parsed = Vec<T::Output>;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        T::parser()
            .separated_by(just(Token::Comma))
            .at_least(MIN)
            .collect()
            .boxed()
    }
}

impl<'t, T: HasParser<'t>, const MIN: usize> OptionalField<'t, Vec<T>> for StrictList<MIN>
where
    T::Output: 't,
{
    fn absent() -> Self::Parsed {
        Vec::new()
    }
}
