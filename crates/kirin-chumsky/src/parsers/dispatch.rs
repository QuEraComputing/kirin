//! Dispatch generated statement parsers by their leading keyword.
use crate::{BoxedParser, ParserError, Token, TokenInput};
use chumsky::{error::RichPattern, label::LabelError, prelude::*};

/// Peek past the result prefix and namespace, then try the first possible
/// variant. The actual parser still checks every token. Keep ordered choice
/// for ambiguous prefixes, overloaded statements and diagnostic recovery.
#[doc(hidden)]
pub fn keyword_choice<'t, I: TokenInput<'t>, O: 't>(
    depth: usize,
    select: fn(&str, Option<&str>) -> Option<usize>,
    parsers: Vec<BoxedParser<'t, I, O>>,
    tail: Vec<BoxedParser<'t, I, O>>,
) -> BoxedParser<'t, I, O> {
    custom::<_, I, _, ParserError<'t>>(move |input| {
        let start = input.save();
        while matches!(input.peek(), Some(Token::SSAValue(_))) {
            input.next();
            if !matches!(input.next(), Some(Token::Comma)) {
                break;
            }
        }
        for _ in 0..depth {
            input.next();
            input.next();
        }
        let index = match input.next() {
            Some(Token::Identifier(keyword)) => {
                let suffix = match input.next() {
                    Some(Token::Dot) => match input.next() {
                        Some(Token::Identifier(s)) => Some(s),
                        _ => None,
                    },
                    _ => None,
                };
                select(keyword, suffix)
            }
            _ => None,
        };
        input.rewind(start);
        // An unknown keyword cannot match this run. Try later wrappers
        // before re-running the group to collect the normal diagnostics.
        // Parse through or_not so Chumsky retains earlier failures when
        // an alternative is rejected. InputRef::parse otherwise takes them.
        let runs = match index {
            Some(i) => [
                &parsers[i..=i],
                &parsers[..i],
                &parsers[i + 1..],
                tail.as_slice(),
            ],
            None => [tail.as_slice(), parsers.as_slice(), &[], &[]],
        };
        for parser in runs.into_iter().flatten() {
            if let Some(value) = input.parse(parser.or_not())? {
                return Ok(value);
            }
        }
        // Each alternative contributed its own diagnostics. No new
        // expectations belong to the dispatch itself.
        let cursor = input.cursor();
        Err(
            <Rich<Token> as LabelError<I, RichPattern<Token>>>::expected_found(
                [],
                None,
                input.span_since(&cursor),
            ),
        )
    })
    .boxed()
}
