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
        select! {
            Token::Identifier(id) => Some(Cow::Borrowed(id)),
            Token::StringLit(s) => unescape_string_literal(&s).map(Cow::Owned),
        }
        .labelled("string")
        .try_map_with(|text, extra| {
            let text = text.ok_or_else(|| Rich::custom(extra.span(), "invalid string literal"))?;
            text.parse().map_err(|err| Rich::custom(extra.span(), err))
        })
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

    #[test]
    fn validates_bare_and_decoded_text_at_the_original_span() {
        let tokens = [
            Token::Identifier("true"),
            Token::StringLit(r#""tr\u{75}e""#.into()),
            Token::Identifier("other"),
            Token::StringLit(r#""\q""#.into()),
        ];
        let parser = FieldParser::string_literal::<&[Token], bool>();
        for token in &tokens[..2] {
            assert!(parser.parse(std::slice::from_ref(token)).unwrap());
        }

        let invalid = "other".parse::<bool>().unwrap_err().to_string();
        for (token, message) in tokens[2..]
            .iter()
            .zip([invalid.as_str(), "invalid string literal"])
        {
            let errors = parser.parse(std::slice::from_ref(token)).into_errors();
            assert_eq!(errors[0].span().into_range(), 0..1);
            assert!(errors[0].to_string().contains(message));
        }
    }
}
