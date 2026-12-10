use crate::ast::*;
use crate::traits::*;
use chumsky::prelude::*;
use kirin_lexer::Token;

use super::{block, callable_cfg, cfg, digraph, ungraph};

/// Parses a body of any kind for a `Body` field.
///
/// Each kind starts with its own keyword, so the text picks the variant:
///
/// ```text
/// block ^bb0(%x: i32) { ... }
/// cfg { ^bb0(%x: i32) { ... } }
/// digraph ^dg0(%x: i32) { ... }
/// ungraph ^ug0(%x: i32) { ... }
/// ```
///
/// A Block and a one-block CFG differ by the `block` or `cfg` keyword.
pub fn body<'t, I, T, S>(
    language: RecursiveParser<'t, I, S>,
) -> impl Parser<'t, I, Body<'t, <T as HasParser<'t>>::Output, S>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
    S: Clone,
{
    choice((
        block::<_, T, S>(language.clone()).map(Body::Block),
        cfg::<_, T, S>(language.clone()).map(Body::CFG),
        digraph::<_, T, S>(language.clone()).map(Body::DiGraph),
        ungraph::<_, T, S>(language).map(Body::UnGraph),
    ))
    .labelled("body")
}

/// Parses a body of any kind in the callable position of `{body:callable}`.
///
/// A CFG drops its `cfg` keyword here and appears as `{ ^bb0(...) { ... } }`.
/// Any other kind keeps its keyword inside the braces, as in
/// `{ digraph ^dg0(...) { ... } }`. The bare tagged form of [`body`] is
/// also accepted.
pub fn callable_body<'t, I, T, S>(
    language: RecursiveParser<'t, I, S>,
) -> impl Parser<'t, I, Body<'t, <T as HasParser<'t>>::Output, S>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
    S: Clone,
{
    choice((
        callable_cfg::<_, T, S>(language.clone()).map(Body::CFG),
        body::<_, T, S>(language.clone()).delimited_by(just(Token::LBrace), just(Token::RBrace)),
        body::<_, T, S>(language),
    ))
    .labelled("callable body")
}
