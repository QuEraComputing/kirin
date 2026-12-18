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
        select! {
            Token::StringLit(s) => unescape_string_literal(&s),
            Token::Identifier(id) => Some(id.to_string()),
        }
        .try_map_with(|text, extra| {
            text.ok_or_else(|| Rich::custom(extra.span(), "invalid string literal"))
        })
        .labelled("string")
        .boxed()
    }
}

impl DirectlyParsable for String {}

impl<'t> HasParser<'t> for crate::SymbolName<'t> {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        crate::symbol().boxed()
    }
}

impl<'t> HasParser<'t> for crate::NameofSSAValue<'t> {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        crate::nameof_ssa().boxed()
    }
}
