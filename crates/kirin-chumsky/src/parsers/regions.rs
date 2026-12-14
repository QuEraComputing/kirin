//! Regions: a body's statements, captured while parsing the statement that
//! owns the body and parsed afterwards by [`parse_ast`](crate::parse_ast).
use super::graphs::{not_yield, yield_clause};
use super::ssa_name;
use crate::ast::{Region, RegionContent, RegionKind, RegionStatement, Spanned};
use crate::traits::*;
use chumsky::prelude::*;
use kirin_lexer::Token;

/// Capture a braced body without parsing its statements. Counting braces
/// needs no recursion, however deeply the body nests.
pub fn braced_region<'t, I: TokenInput<'t>>(kind: RegionKind) -> BoxedParser<'t, I, Region> {
    let skip = custom(|input| {
        let mut depth = 0usize;
        loop {
            match input.peek() {
                Some(Token::LBrace) => depth += 1,
                Some(Token::RBrace) if depth > 0 => depth -= 1,
                Some(Token::RBrace) | None => return Ok(()),
                Some(_) => {}
            }
            input.skip();
        }
    });
    just(Token::LBrace)
        .map_with(|_, e| e.span())
        .then_ignore(skip)
        .then(just(Token::RBrace).map_with(|_, e| e.span()))
        .map(move |(open, close): (SimpleSpan, SimpleSpan)| Region {
            span: SimpleSpan::from(open.end..close.start),
            kind,
        })
        .labelled("body")
        .boxed()
}

/// Capture an ordered body, `{ statements <tail> yields }`, whose statements
/// end at the literal `tail`.
pub fn ordered_region<'t, I: TokenInput<'t>>(
    tail: &'static [Token<'static>],
) -> BoxedParser<'t, I, Region> {
    braced_region(RegionKind::Ordered(tail))
}

/// Parse a region's content: statements of the language `L` in the grammar
/// `kind` names. Their own regions stay unparsed.
pub fn region_content<'t, I, L>(
    kind: RegionKind,
) -> BoxedParser<'t, I, RegionContent<'t, L::Output>>
where
    I: TokenInput<'t>,
    L: HasParser<'t>,
    L::Output: 't,
{
    let statement = L::parser().map_with(|statement, e| RegionStatement {
        statement: Spanned::new(statement, e.span()),
        edge: None,
    });
    let content = |statements, yields| RegionContent { statements, yields };
    match kind {
        RegionKind::Block => statement
            .then_ignore(just(Token::Semicolon))
            .repeated()
            .collect()
            .map(move |statements| content(statements, Vec::new()))
            .labelled("block body statements")
            .boxed(),
        RegionKind::DiGraph => not_yield()
            .ignore_then(statement)
            .then_ignore(just(Token::Semicolon))
            .repeated()
            .collect()
            .then(yield_clause().or_not())
            .map(move |(statements, yields)| content(statements, yields.unwrap_or_default()))
            .labelled("digraph body statements")
            .boxed(),
        RegionKind::UnGraph => just(Token::Identifier("edge"))
            .map_with(|_, e| e.span())
            .or_not()
            .then(statement)
            .then_ignore(just(Token::Semicolon))
            .map(|(edge, statement)| RegionStatement { edge, ..statement })
            .repeated()
            .collect()
            .map(move |statements| content(statements, Vec::new()))
            .labelled("ungraph body statements")
            .boxed(),
        RegionKind::Ordered(tail_tokens) => {
            let tail = tail_tokens.iter().fold(empty().boxed(), |parser, token| {
                parser.then_ignore(just(token.clone())).boxed()
            });
            // The tail ends the statements, even where a statement of the
            // language starts with the same keyword.
            let statement = if tail_tokens.is_empty() {
                statement.boxed()
            } else {
                tail.clone().not().ignore_then(statement).boxed()
            };
            statement
                .repeated()
                .collect()
                .then_ignore(tail)
                .then(ssa_name().separated_by(just(Token::Comma)).collect())
                .map(move |(statements, yields)| content(statements, yields))
                .boxed()
        }
    }
}
