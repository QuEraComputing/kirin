use crate::ast::*;
use crate::traits::*;
use chumsky::prelude::*;
use kirin_lexer::Token;

use super::values::ssa_name;

// ---- Component parsers for format projections ----

/// Parses a comma-separated port list without surrounding parentheses.
///
/// Matches: `%name: Type, %name: Type`
///
/// This is the standalone component parser for `{body:ports}` projections.
/// Unlike `block_argument_list()`, it does NOT expect surrounding `(` `)`.
pub fn port_list<'t, I, T>()
-> impl Parser<'t, I, Vec<Spanned<BlockArgument<'t, <T as HasParser<'t>>::Output>>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    super::block_argument::<_, T>()
        .separated_by(just(Token::Comma))
        .allow_trailing()
        .collect::<Vec<_>>()
        .labelled("port list")
}

/// Parses a comma-separated capture list without surrounding parentheses
/// and without the `capture` keyword.
///
/// Matches: `%name: Type, %name: Type`
///
/// This is the standalone component parser for `{body:captures}` projections.
/// The caller is responsible for parsing any surrounding syntax (e.g., `captures (` `)`)
/// via format string literals.
pub fn capture_list<'t, I, T>()
-> impl Parser<'t, I, Vec<Spanned<BlockArgument<'t, <T as HasParser<'t>>::Output>>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    super::block_argument::<_, T>()
        .separated_by(just(Token::Comma))
        .allow_trailing()
        .collect::<Vec<_>>()
        .labelled("capture list")
}

/// Parses a comma-separated list of types (no names).
///
/// Matches: `Type, Type, Type`
///
/// This is the standalone component parser for `{body:yields}` projections.
pub fn yield_type_list<'t, I, T>()
-> impl Parser<'t, I, Vec<Spanned<<T as HasParser<'t>>::Output>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    T::parser()
        .map_with(|ty, e| Spanned {
            value: ty,
            span: e.span(),
        })
        .separated_by(just(Token::Comma))
        .allow_trailing()
        .collect::<Vec<_>>()
        .labelled("yield type list")
}

// ---- End component parsers ----

/// Parses a `capture(...)` clause.
///
/// Matches: `capture(%name: Type, ...)`
fn capture_clause<'t, I, T>()
-> impl Parser<'t, I, Vec<Spanned<BlockArgument<'t, <T as HasParser<'t>>::Output>>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    just(Token::Identifier("capture"))
        .ignore_then(super::block_argument_list::<_, T>())
        .labelled("capture clause")
}

/// Parses a graph header: `^name(%port: Type, ...) [capture(%cap: Type, ...)]`
fn graph_header<'t, I, T>()
-> impl Parser<'t, I, Spanned<GraphHeader<'t, <T as HasParser<'t>>::Output>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    let ports = super::block_argument_list::<_, T>()
        .or_not()
        .map(|args| args.unwrap_or_default());

    let captures = capture_clause::<_, T>()
        .or_not()
        .map(|caps| caps.unwrap_or_default());

    super::block_label()
        .then(ports)
        .then(captures)
        .map_with(|((label, ports), captures), e| Spanned {
            value: GraphHeader {
                name: label.name,
                ports,
                captures,
            },
            span: e.span(),
        })
        .labelled("graph header")
}

/// Succeeds without consuming input unless the next token is `yield`.
///
/// Same outcome as `just(yield).not()`, but builds an error only when it fails.
pub(super) fn not_yield<'t, I>() -> impl Parser<'t, I, (), ParserError<'t>> + Clone
where
    I: TokenInput<'t>,
{
    custom(|inp| {
        let before = inp.save();
        match inp.next() {
            Some(found @ Token::Identifier("yield")) => {
                let span = inp.span_since(before.cursor());
                inp.rewind(before);
                Err(chumsky::error::LabelError::<I, _>::expected_found(
                    [chumsky::DefaultExpected::SomethingElse],
                    Some(found.into()),
                    span,
                ))
            }
            _ => {
                inp.rewind(before);
                Ok(())
            }
        }
    })
}

/// Parses a `yield %v0, %v1;` clause.
pub(super) fn yield_clause<'t, I>() -> impl Parser<'t, I, Vec<Spanned<&'t str>>, ParserError<'t>>
where
    I: TokenInput<'t>,
{
    just(Token::Identifier("yield"))
        .ignore_then(
            ssa_name()
                .separated_by(just(Token::Comma))
                .allow_trailing()
                .collect::<Vec<_>>(),
        )
        .then_ignore(just(Token::Semicolon))
        .labelled("yield clause")
}

/// Parses a directed graph: `digraph ^g(%p: T) capture(%c: T) { ... }`.
pub fn digraph<'t, I, T>()
-> impl Parser<'t, I, DiGraph<'t, <T as HasParser<'t>>::Output>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    just(Token::Identifier("digraph"))
        .ignore_then(graph_header::<_, T>())
        .then(super::braced_region(RegionKind::DiGraph))
        .map(|(header, body)| {
            let h = header.value;
            DiGraph {
                name: Some(h.name),
                ports: h.ports,
                captures: h.captures,
                body,
            }
        })
        .labelled("digraph")
}

/// Parses an undirected graph: `ungraph ^g(%p: T) { edge %w = wire; ... }`.
pub fn ungraph<'t, I, T>()
-> impl Parser<'t, I, UnGraph<'t, <T as HasParser<'t>>::Output>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    just(Token::Identifier("ungraph"))
        .ignore_then(graph_header::<_, T>())
        .then(super::braced_region(RegionKind::UnGraph))
        .map(|(header, body)| {
            let h = header.value;
            UnGraph {
                name: Some(h.name),
                ports: h.ports,
                captures: h.captures,
                body,
            }
        })
        .labelled("ungraph")
}
