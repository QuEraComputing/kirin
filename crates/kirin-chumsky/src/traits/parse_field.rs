use super::{BoxedParser, TokenInput};
use chumsky::prelude::*;

/// Parses the contents of a dialect attribute field.
///
/// By default the field's Rust type supplies the parser. A dialect can select
/// a different implementation with `#[chumsky(with = Adapter)]`. Delimiters
/// and other surrounding tokens belong to the statement format.
/// Explicit adapters and built-in list, array, and optional field adapters use
/// [`EmitIR`](super::EmitIR) to convert the parsed value into the stored attribute.
pub trait ParseField<'t, T> {
    type Parsed: Clone + PartialEq;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed>;
}

/// Supplies the parsed field value when the enclosing optional section is absent.
pub trait OptionalField<'t, T>: ParseField<'t, T> {
    fn absent() -> Self::Parsed;
}

/// Parser combinators shared by the built-in and downstream field adapters.
pub struct FieldParser;

impl FieldParser {
    /// Parse an ordered, comma-separated list, accepting a trailing comma.
    pub fn list<'t, I: TokenInput<'t>, T: 't>(
        item: BoxedParser<'t, I, T>,
    ) -> BoxedParser<'t, I, Vec<T>> {
        item.separated_by(just(kirin_lexer::Token::Comma))
            .allow_trailing()
            .collect::<Vec<_>>()
            .boxed()
    }
}

impl<'t, T: super::HasParser<'t>> ParseField<'t, T> for T {
    type Parsed = T::Output;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        <T as super::HasParser<'t>>::parser()
    }
}
