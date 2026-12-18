use std::ops::Range;

use logos::{Lexer, Logos};

use crate::Token;

/// The dimension list of a ranked type such as `array<?x4xi64>` or
/// `tensor<4x4xf32>`. Right after `<` that follows an identifier, a run of
/// `<extent>x` pairs is split into an extent token and an `x` identifier, so
/// the element type after the last `x` lexes on its own. Outside this position,
/// `4xi64` stays an integer followed by an identifier.
///
/// The run is used only when the character after its last `x` cannot continue
/// an extent. So `foo<0x10>` keeps the hexadecimal literal `0x10`, while
/// `foo<0xf32>` is a zero extent of `f32`, as in MLIR.
///
/// The lexer cannot tell a type from hex digits, so like MLIR's dimension
/// lists it always prefers the dimension reading here: `foo<0xff>` is a zero
/// extent followed by the identifier `ff`, while `foo<0x1f>` stays a hexadecimal
/// literal. A grammar that takes an integer right after `ident<` should write it
/// in decimal.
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
    /// Lex the dimension list at the current position of `lexer`, advancing it
    /// past the list. Returns no tokens and leaves `lexer` unchanged when the
    /// text there is not a dimension list.
    pub(super) fn lex(lexer: &mut Lexer<'src, Token<'src>>) -> Vec<(Token<'src>, Range<usize>)> {
        let offset = lexer.span().end;
        let remainder = lexer.remainder();
        let mut dimension = Self::lexer(remainder);
        let mut tokens = Vec::new();
        let mut end = 0;
        while let Some(Ok(Self::Extent(extent))) = dimension.next() {
            let extent_span = dimension.span();
            let Some(Ok(Self::Separator)) = dimension.next() else {
                break;
            };
            let separator_span = dimension.span();
            let extent = if extent == "?" {
                Token::QuestionMark
            } else {
                Token::Int(extent)
            };
            tokens.push((extent, offset + extent_span.start..offset + extent_span.end));
            tokens.push((
                Token::Identifier("x"),
                offset + separator_span.start..offset + separator_span.end,
            ));
            end = separator_span.end;
        }
        let continues_extent = remainder[end..]
            .trim_start()
            .starts_with(|c: char| c.is_ascii_digit() || c == '?');
        if continues_extent {
            return Vec::new();
        }
        lexer.bump(end);
        tokens
    }
}

#[cfg(test)]
mod tests {
    use crate::{Token, lex_source};

    fn tokens(source: &str) -> Vec<Token<'_>> {
        lex_source(source).map(|(token, _)| token).collect()
    }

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
    fn any_type_name_opens_a_dimension_list() {
        assert_eq!(
            tokens("tensor<4x?xvector<2xf32>>"),
            [
                Token::Identifier("tensor"),
                Token::LAngle,
                Token::Int("4"),
                Token::Identifier("x"),
                Token::QuestionMark,
                Token::Identifier("x"),
                Token::Identifier("vector"),
                Token::LAngle,
                Token::Int("2"),
                Token::Identifier("x"),
                Token::Identifier("f32"),
                Token::RAngle,
                Token::RAngle,
            ],
        );
    }

    #[test]
    fn hexadecimal_literals_after_an_angle_stay_whole() {
        assert_eq!(
            tokens("foo<0x10>"),
            [
                Token::Identifier("foo"),
                Token::LAngle,
                Token::Unsigned("10"),
                Token::RAngle,
            ],
        );
        // A hex run that starts with a letter reads as a zero extent, as
        // `array<0xf32>` must.
        assert_eq!(
            tokens("foo<0xff>"),
            [
                Token::Identifier("foo"),
                Token::LAngle,
                Token::Int("0"),
                Token::Identifier("x"),
                Token::Identifier("ff"),
                Token::RAngle,
            ],
        );
        // Without a preceding identifier, `<` opens no dimension list.
        assert_eq!(
            tokens("%a < 4xi64"),
            [
                Token::SSAValue("a"),
                Token::LAngle,
                Token::Int("4"),
                Token::Identifier("xi64"),
            ],
        );
    }
}
