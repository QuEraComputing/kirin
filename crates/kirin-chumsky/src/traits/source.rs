//! The tokens of a source, with each brace's match, so a region's tokens can
//! be handed to the parser with the bodies nested in it folded away.
use std::ops::Range;

use chumsky::span::SimpleSpan;
use kirin_lexer::{Token, lex_source};

/// Definition text and the corresponding part of the program's token buffer.
/// Only the program reader constructs these, keeping byte offsets and tokens aligned.
#[doc(hidden)]
pub struct DefinitionInput<'t> {
    pub(super) text: &'t str,
    tokens: &'t [(Token<'t>, SimpleSpan)],
    offset: usize,
}

impl<'t> DefinitionInput<'t> {
    pub(crate) fn new(
        src: &'t str,
        declaration: &'t [(Token<'t>, SimpleSpan)],
        span: SimpleSpan,
    ) -> Self {
        let start = declaration.partition_point(|(_, pos)| pos.start < span.start);
        let end = declaration.partition_point(|(_, pos)| pos.start < span.end);
        Self {
            text: &src[span.start..span.end],
            tokens: &declaration[start..end],
            offset: span.start,
        }
    }

    /// Match standalone parsing's definition-relative region and error spans.
    pub fn parse_ast<L>(self) -> Result<crate::ast::Parsed<'t, L::Output>, Vec<super::ParseError>>
    where
        L: super::HasParser<'t>,
        L::Output: 't,
    {
        let tokens = self
            .tokens
            .iter()
            .map(|(token, pos)| {
                let range = pos.start - self.offset..pos.end - self.offset;
                (token.clone(), SimpleSpan::from(range))
            })
            .collect();
        super::has_parser::parse_source::<L>(SourceTokens::from_tokens(tokens), self.text.len())
    }
}

/// A lexed source.
pub(crate) struct SourceTokens<'t> {
    tokens: Vec<(Token<'t>, SimpleSpan)>,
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
        let tokens: Vec<_> = lex_source(input)
            .map(|(token, span)| (token, SimpleSpan::from(span)))
            .collect();
        Self::from_tokens(tokens)
    }

    fn from_tokens(tokens: Vec<(Token<'t>, SimpleSpan)>) -> Self {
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
        Self { tokens, closes }
    }

    /// The indices of the tokens that start inside `span`.
    pub fn indices(&self, span: Range<usize>) -> Range<usize> {
        let from = self.tokens.partition_point(|(_, s)| s.start < span.start);
        let to = self.tokens.partition_point(|(_, s)| s.start < span.end);
        from..to
    }

    pub fn tokens(&self, indices: Range<usize>) -> &[(Token<'t>, SimpleSpan)] {
        &self.tokens[indices]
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
                tokens: self.tokens[indices].to_vec(),
                folded: Vec::new(),
            };
        }
        let (mut tokens, mut folded) = (Vec::new(), Vec::new());
        let mut index = indices.start;
        while index < indices.end {
            tokens.push(self.tokens[index].clone());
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
                    let (open, close_span) = (self.tokens[index].1, self.tokens[close].1);
                    folded.push(SimpleSpan::from(open.end..close_span.start));
                    tokens.push(self.tokens[close].clone());
                    index = close + 1;
                }
                _ => index += 1,
            }
        }
        RegionTokens { tokens, folded }
    }
}
