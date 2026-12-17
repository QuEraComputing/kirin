use std::ops::Range;

use logos::{Lexer, Logos};

use crate::Token;

/// After `name<`, recognize the dimensions of a ranked type separately from its
/// element type, whatever the type's name is.
/// For example, `0xi64` starts with a zero extent here, and `x` in `xi64`
/// elsewhere is part of an identifier.
#[derive(Logos)]
#[logos(skip r"[ \t\n\r\f]+")]
#[logos(skip(r"//[^\n\r]*", allow_greedy = true))]
#[logos(skip r"/\*([^*]|\*+[^*/])*\*+/")]
pub(super) enum RankedDimension<'src> {
    #[regex(r"[0-9]+|\?", |lex| lex.slice())]
    Extent(&'src str),
    #[token("x")]
    Separator,
}

impl<'src> RankedDimension<'src> {
    pub(super) fn lex(
        lexer: &mut Lexer<'src, Token<'src>>,
    ) -> Option<[(Token<'src>, Range<usize>); 2]> {
        let offset = lexer.span().end;
        let mut dimension = Self::lexer(lexer.remainder());
        let Ok(Self::Extent(extent)) = dimension.next()? else {
            return None;
        };
        let extent_span = dimension.span();
        let Ok(Self::Separator) = dimension.next()? else {
            return None;
        };
        let separator_span = dimension.span();

        // Advance the source lexer only when both parts form a dimension.
        lexer.bump(separator_span.end);
        let extent = if extent == "?" {
            Token::QuestionMark
        } else {
            Token::Int(extent)
        };
        Some([
            (extent, offset + extent_span.start..offset + extent_span.end),
            (
                Token::Identifier("x"),
                offset + separator_span.start..offset + separator_span.end,
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use crate::{Token, lex_source};

    #[test]
    fn compact_dimensions_keep_source_spans_and_other_tokens() {
        let tokens: Vec<_> = lex_source("array<?x0xi64> 0x4 xi64").collect();
        assert_eq!(
            tokens,
            [
                (Token::Identifier("array"), 0..5),
                (Token::LAngle, 5..6),
                (Token::QuestionMark, 6..7),
                (Token::Identifier("x"), 7..8),
                (Token::Int("0"), 8..9),
                (Token::Identifier("x"), 9..10),
                (Token::Identifier("i64"), 10..13),
                (Token::RAngle, 13..14),
                (Token::Unsigned("4"), 15..18),
                (Token::Identifier("xi64"), 19..23),
            ],
        );
    }

    #[test]
    fn compact_dimensions_do_not_depend_on_the_type_name() {
        let tokens: Vec<_> = lex_source("tensor<4x?xf32>")
            .map(|(token, _)| token)
            .collect();
        assert_eq!(
            tokens,
            [
                Token::Identifier("tensor"),
                Token::LAngle,
                Token::Int("4"),
                Token::Identifier("x"),
                Token::QuestionMark,
                Token::Identifier("x"),
                Token::Identifier("f32"),
                Token::RAngle,
            ],
        );
    }

    #[test]
    fn hex_literal_right_after_name_angle_lexes_as_a_dimension() {
        let tokens: Vec<_> = lex_source("bits<0x10> <0x10>")
            .map(|(token, _)| token)
            .collect();
        assert_eq!(
            tokens,
            [
                Token::Identifier("bits"),
                Token::LAngle,
                Token::Int("0"),
                Token::Identifier("x"),
                Token::Int("10"),
                Token::RAngle,
                Token::LAngle,
                Token::Unsigned("10"),
                Token::RAngle,
            ],
        );
    }
}
