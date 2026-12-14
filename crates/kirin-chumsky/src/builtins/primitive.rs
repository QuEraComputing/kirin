use chumsky::prelude::*;
use kirin_lexer::{Token, unescape_string_literal};

use crate::traits::{BoxedParser, DirectlyParsable, HasParser, TokenInput};

/// Borrow one bare identifier from the input. Use `String` for fields that
/// also accept quoted text, since decoding escapes can require storage.
impl<'t> HasParser<'t> for &'t str {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        crate::any_identifier().map(|id| id.value).boxed()
    }
}

impl<'t> HasParser<'t> for bool {
    type Output = bool;

    fn parser<I>() -> BoxedParser<'t, I, Self::Output>
    where
        I: TokenInput<'t>,
    {
        select! {
            Token::Identifier("true") => true,
            Token::Identifier("false") => false,
        }
        .labelled("bool")
        .boxed()
    }
}

impl DirectlyParsable for bool {}

impl<'t> HasParser<'t> for String {
    type Output = String;

    fn parser<I>() -> BoxedParser<'t, I, Self::Output>
    where
        I: TokenInput<'t>,
    {
        let quoted = select! { Token::StringLit(s) => s }.try_map(|literal, span| {
            unescape_string_literal(&literal)
                .ok_or_else(|| Rich::custom(span, "invalid string literal"))
        });
        quoted
            .or(select! { Token::Identifier(id) => id.to_string() })
            .labelled("string")
            .boxed()
    }
}

impl DirectlyParsable for String {}
