//! The tokens of a source, with each brace's match, so a region's tokens can
//! be handed to the parser with the bodies nested in it folded away.
use std::borrow::Cow;
use std::ops::Range;

use chumsky::span::SimpleSpan;
use kirin_lexer::{Token, lex_source};

/// A part of a source whose tokens were already lexed with the whole source.
///
/// The program reader hands one of these to each declaration it emits, so a
/// definition or module is parsed from the program's tokens instead of being
/// lexed again. Spans seen by the parser, its errors and the AST are relative
/// to the start of its text, as if the text had been parsed alone.
/// Only this crate constructs one, which keeps the text and tokens aligned.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct LexedInput<'t> {
    text: &'t str,
    /// Tokens positioned in the whole source, `base` bytes before `text`.
    tokens: &'t [(Token<'t>, SimpleSpan)],
    base: usize,
}

impl<'t> LexedInput<'t> {
    /// All of `text`, whose tokens are `tokens` (or a part of them that covers
    /// every span this input is sliced to).
    pub(crate) fn new(text: &'t str, tokens: &'t [(Token<'t>, SimpleSpan)]) -> Self {
        Self {
            text,
            tokens,
            base: 0,
        }
    }

    /// The part at `span`, which is relative to this input.
    pub(crate) fn slice(self, span: SimpleSpan) -> Self {
        let (start, end) = (self.base + span.start, self.base + span.end);
        let from = self.tokens.partition_point(|(_, pos)| pos.start < start);
        let to = self.tokens.partition_point(|(_, pos)| pos.start < end);
        Self {
            text: &self.text[span.start..span.end],
            tokens: &self.tokens[from..to],
            base: start,
        }
    }

    pub(crate) fn text(self) -> &'t str {
        self.text
    }

    /// The tokens, borrowed, with the brace index of this part alone.
    pub(crate) fn source(self) -> SourceTokens<'t> {
        SourceTokens::from_tokens(Cow::Borrowed(self.tokens), self.base)
    }

    /// Parse as [`parse_ast`](super::parse_ast) parses the text alone.
    pub fn parse_ast<L>(self) -> Result<crate::ast::Parsed<'t, L::Output>, Vec<super::ParseError>>
    where
        L: super::HasParser<'t>,
        L::Output: 't,
    {
        super::has_parser::parse_source::<L>(self.source(), self.text.len())
    }
}

/// Lex `input`, with spans as byte ranges into it.
pub(crate) fn lex(input: &str) -> Vec<(Token<'_>, SimpleSpan)> {
    lex_source(input)
        .map(|(token, span)| (token, SimpleSpan::from(span)))
        .collect()
}

/// A lexed source. Its tokens may be borrowed from a larger source they
/// start `base` bytes into; every span leaving it is relative to `base`.
pub(crate) struct SourceTokens<'t> {
    tokens: Cow<'t, [(Token<'t>, SimpleSpan)]>,
    base: usize,
    /// The index of the `}` matching each `{`, if it has one.
    closes: Vec<Option<usize>>,
}

/// The tokens one parse sees, and the nested groups folded out of them.
pub(crate) struct RegionTokens<'t> {
    pub tokens: Vec<(Token<'t>, SimpleSpan)>,
    /// The span between the braces of each folded group.
    pub folded: Vec<SimpleSpan>,
}

impl<'t> SourceTokens<'t> {
    pub fn new(input: &'t str) -> Self {
        Self::from_tokens(Cow::Owned(lex(input)), 0)
    }

    fn from_tokens(tokens: Cow<'t, [(Token<'t>, SimpleSpan)]>, base: usize) -> Self {
        let mut closes = vec![None; tokens.len()];
        let mut open = Vec::new();
        for (index, (token, _)) in tokens.iter().enumerate() {
            match token {
                Token::LBrace => open.push(index),
                Token::RBrace => {
                    if let Some(start) = open.pop() {
                        closes[start] = Some(index);
                    }
                }
                _ => {}
            }
        }
        Self {
            tokens,
            base,
            closes,
        }
    }

    /// The indices of the tokens that start inside `span`.
    pub fn indices(&self, span: Range<usize>) -> Range<usize> {
        let (start, end) = (self.base + span.start, self.base + span.end);
        let from = self.tokens.partition_point(|(_, s)| s.start < start);
        let to = self.tokens.partition_point(|(_, s)| s.start < end);
        from..to
    }

    /// The token at `index`, with its span relative to `base`.
    fn token(&self, index: usize) -> (Token<'t>, SimpleSpan) {
        let (token, span) = &self.tokens[index];
        let span = SimpleSpan::from(span.start - self.base..span.end - self.base);
        (token.clone(), span)
    }

    /// The tokens at `indices`, with the content of each brace group in
    /// them left out when `fold` holds. A folded group keeps its braces at
    /// their positions, so a region capture spans the same text, and finding
    /// its end takes one step instead of a scan of everything nested in it.
    ///
    /// Two kinds of group are parsed in place by the statement that owns
    /// them, so they stay, and the bodies inside them are folded instead: a
    /// CFG's blocks, which open with a block label, and a callable's tagged
    /// body, which opens with `block`, `digraph` or `ungraph`. Both end with
    /// a body's `}`, which a body never does: its statements end with `;`
    /// and an ordered body with its yields. So no body is kept, every group
    /// inside a kept one is folded, and keeping costs one scan of the group.
    /// Keeping is always exact; a CFG written with `;` after its last block
    /// is folded and takes the exact parse.
    pub fn region(&self, indices: Range<usize>, fold: bool) -> RegionTokens<'t> {
        if !fold {
            return RegionTokens {
                tokens: indices.map(|index| self.token(index)).collect(),
                folded: Vec::new(),
            };
        }
        let (mut tokens, mut folded) = (Vec::new(), Vec::new());
        let mut index = indices.start;
        while index < indices.end {
            tokens.push(self.token(index));
            let close = self.closes[index];
            let kept = match (self.tokens.get(index + 1), close) {
                (
                    Some((Token::Block(_) | Token::Identifier("block" | "digraph" | "ungraph"), _)),
                    Some(close),
                ) => matches!(self.tokens[close - 1].0, Token::RBrace),
                _ => false,
            };
            let foldable = matches!(self.tokens[index].0, Token::LBrace) && !kept;
            match close {
                // An empty group has nothing to fold.
                Some(close) if foldable && index + 1 < close && close < indices.end => {
                    let (open, end) = (self.token(index).1, self.token(close));
                    folded.push(SimpleSpan::from(open.end..end.1.start));
                    tokens.push(end);
                    index = close + 1;
                }
                _ => index += 1,
            }
        }
        RegionTokens { tokens, folded }
    }
}
