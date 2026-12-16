//! Regions: a body's statements, captured while parsing the statement that
//! owns the body and parsed afterwards by [`parse_ast`](crate::parse_ast).
use super::graphs::{not_yield, yield_clause};
use crate::ast::{Region, RegionContent, RegionKind, RegionStatement, Spanned};
use crate::traits::*;
use chumsky::prelude::*;
use chumsky::span::SimpleSpan;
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
///
/// # Panics
///
/// If `tail` is empty, holds an SSA name or is a lone `,`. The tail is the
/// only separator between the statements and the yields, and the exit is
/// split off the end past the yields' names and commas.
pub fn ordered_region<'t, I: TokenInput<'t>>(
    tail: &'static [Token<'static>],
) -> BoxedParser<'t, I, Region> {
    assert!(
        !tail.is_empty()
            && !tail.iter().any(|t| matches!(t, Token::SSAValue(_)))
            && tail != [Token::Comma],
        "an ordered body needs a literal tail without SSA names that is not a lone `,`"
    );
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
    statement_content(L::parser(), kind)
}

/// Parse a region's content with a statement parser that was built once, so
/// one parser serves every body of a parse.
pub(crate) fn statement_content<'t, I, O>(
    statement: BoxedParser<'t, I, O>,
    kind: RegionKind,
) -> BoxedParser<'t, I, RegionContent<'t, O>>
where
    I: TokenInput<'t>,
    O: 't,
{
    let statement = statement.map_with(|statement, e| RegionStatement {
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
        // The exit is split off first; see `split_ordered_exit`.
        RegionKind::Ordered(_) => statement
            .repeated()
            .collect()
            .map(move |statements| content(statements, Vec::new()))
            .boxed(),
    }
}

/// Split an ordered body's exit, `tail yields`, off the end of its tokens.
/// Returns where the statements end and the yields. The yields are SSA names
/// separated by commas up to the end, and the literal tail, which holds no
/// SSA name, comes right before them, so the split is exact: no statement
/// can take the exit, however it ends.
pub(crate) fn split_ordered_exit<'t>(
    tokens: &[(Token<'t>, SimpleSpan)],
    tail: &[Token<'static>],
) -> Option<(usize, Vec<Spanned<&'t str>>)> {
    let mut end = tokens.len();
    let mut yields = Vec::new();
    if let Some((Token::SSAValue(name), span)) = tokens.last() {
        yields.push(Spanned::new(*name, *span));
        end -= 1;
        while let [.., (Token::SSAValue(name), span), (Token::Comma, _)] = &tokens[..end] {
            yields.push(Spanned::new(*name, *span));
            end -= 2;
        }
    }
    yields.reverse();
    let start = end.checked_sub(tail.len())?;
    let matches = tokens[start..end]
        .iter()
        .zip(tail)
        .all(|((token, _), expected)| token == expected);
    matches.then_some((start, yields))
}
