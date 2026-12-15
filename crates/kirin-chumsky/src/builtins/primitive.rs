use std::{borrow::Cow, fmt::Display, str::FromStr};

use chumsky::prelude::*;
use kirin_lexer::{Token, unescape_string_literal};

use crate::traits::{
    BoxedParser, DirectlyParsable, FieldParser, HasParser, ParserError, TokenInput,
};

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

/// The one definition of string syntax: quoted text decoded from its escapes,
/// or a bare identifier borrowed from the input.
fn string_text<'t, I: TokenInput<'t>>() -> impl Parser<'t, I, Cow<'t, str>, ParserError<'t>> + Clone
{
    select! {
        Token::StringLit(s) => unescape_string_literal(&s).map(Cow::Owned),
        Token::Identifier(id) => Some(Cow::Borrowed(id)),
    }
    .try_map_with(|text, extra| {
        text.ok_or_else(|| Rich::custom(extra.span(), "invalid string literal"))
    })
    .labelled("string")
}

impl<'t> HasParser<'t> for String {
    type Output = String;

    fn parser<I>() -> BoxedParser<'t, I, Self::Output>
    where
        I: TokenInput<'t>,
    {
        string_text().map(Cow::into_owned).boxed()
    }
}

impl FieldParser {
    /// Parse a value from the same text a `String` field accepts and validate
    /// it with `FromStr`. A bare identifier is borrowed from the input; quoted
    /// text costs the token copy plus the escape decode.
    #[doc(hidden)]
    pub fn string_literal<'t, I: TokenInput<'t>, T: FromStr>() -> BoxedParser<'t, I, T>
    where
        T::Err: Display,
    {
        string_text()
            .try_map(|text, span| text.parse().map_err(|err| Rich::custom(span, err)))
            .boxed()
    }
}

impl DirectlyParsable for String {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_bare_and_decoded_text_at_the_original_span() {
        let tokens = [
            Token::Identifier("true"),
            Token::StringLit(r#""tr\u{75}e""#.into()),
        ];
        let parser = FieldParser::string_literal::<&[Token], bool>();
        for token in &tokens {
            assert!(parser.parse(std::slice::from_ref(token)).unwrap());
        }

        let invalid = "other".parse::<bool>().unwrap_err().to_string();
        let errors = parser
            .parse(&[Token::Identifier("other")][..])
            .into_errors();
        assert_eq!(errors[0].span().into_range(), 0..1);
        assert!(errors[0].to_string().contains(&invalid));
    }

    #[test]
    fn rejections_do_not_outrank_errors_after_a_backtracked_alternative() {
        // `bool` rejects `""`, so the alternative parses it as a `String` and
        // the real error is the trailing comma, not the abandoned rejection.
        let tokens = [Token::StringLit(r#""""#.into()), Token::Comma];
        let parser = FieldParser::string_literal::<&[Token], bool>()
            .ignored()
            .or(String::parser().ignored())
            .then_ignore(end());
        let errors = parser.parse(&tokens[..]).into_errors();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].span().into_range(), 1..2);
        assert!(errors[0].to_string().contains("end of input"));
    }

    #[test]
    fn undecodable_escapes_report_the_expected_alternatives_like_string() {
        let tokens = [Token::StringLit(r#""\q""#.into())];
        let parser = FieldParser::string_literal::<&[Token], bool>()
            .ignored()
            .or(just(Token::RBracket).ignored());
        let expected = String::parser()
            .ignored()
            .or(just(Token::RBracket).ignored())
            .parse(&tokens[..])
            .into_errors();
        let errors = parser.parse(&tokens[..]).into_errors();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].span(), expected[0].span());
        assert_eq!(errors[0].to_string(), expected[0].to_string());
    }
}
