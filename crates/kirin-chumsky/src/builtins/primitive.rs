use chumsky::prelude::*;
use kirin_lexer::{Token, unescape_string_literal};

use crate::traits::{BoxedParser, DirectlyParsable, HasParser, TokenInput};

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
