use std::{borrow::Cow, fmt::Display, str::FromStr};

use chumsky::prelude::*;
use kirin_lexer::{Token, unescape_string_literal};

use crate::{BoxedParser, FieldParser, TokenInput};

impl FieldParser {
    /// Parse a validated attribute directly from an identifier. Only quoted
    /// text needs a temporary string for escape decoding.
    #[doc(hidden)]
    pub fn string_literal<'t, I: TokenInput<'t>, T: FromStr>() -> BoxedParser<'t, I, T>
    where
        T::Err: Display,
    {
        // Match String::parser's decoding and error position. Only a
        // subsequent FromStr rejection belongs at the token start.
        select! {
            Token::StringLit(s) => unescape_string_literal(&s).map(Cow::Owned),
            Token::Identifier(id) => Some(Cow::Borrowed(id)),
        }
        .try_map_with(|text, extra| {
            text.ok_or_else(|| Rich::custom(extra.span(), "invalid string literal"))
        })
        .labelled("string")
        .try_map(|text, span| text.parse().map_err(|err| Rich::custom(span, err)))
        .boxed()
    }
}

/// Use Kirin string literals for one or more local attribute types.
///
/// Each type needs `Clone`, `PartialEq`, `Display` and `FromStr` with a
/// displayable error. Parsing uses the same quoted text or bare identifiers
/// as a `String` field. Printing always quotes and escapes the displayed text.
/// The displayed text must parse back into the original value.
///
/// This implements [`HasParser`](crate::HasParser), [`DirectlyParsable`](crate::DirectlyParsable)
/// and [`PrettyPrint`](crate::PrettyPrint). Requires the `pretty` feature.
#[macro_export]
macro_rules! impl_string_literal {
    ($($ty:ty),+ $(,)?) => {$(
        impl<'t> $crate::HasParser<'t> for $ty {
            type Output = Self;

            fn parser<I: $crate::TokenInput<'t>>() -> $crate::BoxedParser<'t, I, Self> {
                $crate::FieldParser::string_literal()
            }
        }

        impl $crate::DirectlyParsable for $ty {}

        impl $crate::PrettyPrint for $ty {
            fn namespaced_pretty_print<'a, L: $crate::ir::Dialect + $crate::PrettyPrint>(
                &self,
                doc: &'a $crate::prelude::Document<'a, L>,
                namespace: &[&str],
            ) -> $crate::prelude::ArenaDoc<'a>
            where
                L::Type: ::std::fmt::Display,
            {
                $crate::PrettyPrint::namespaced_pretty_print(
                    &::std::string::ToString::to_string(self), doc, namespace,
                )
            }
        }
    )+};
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HasParser;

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
