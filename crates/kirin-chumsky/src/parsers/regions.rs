//! Components of an ordered directed graph. The dialect supplies delimiters.
use super::ssa_name;
use crate::{ast::Spanned, traits::*};
use chumsky::prelude::*;
use kirin_lexer::Token;

/// Parse consecutive statements without consuming a terminator or a closing brace.
pub fn ordered_statements<'t, I: TokenInput<'t>, S: Clone + 't>(
    language: RecursiveParser<'t, I, S>,
) -> BoxedParser<'t, I, Vec<Spanned<S>>> {
    language
        .map_with(|s, e| Spanned::new(s, e.span()))
        .repeated()
        .collect()
        .boxed()
}

/// Parse zero or more yielded SSA names in source order.
pub fn yield_names<'t, I: TokenInput<'t>>() -> BoxedParser<'t, I, Vec<Spanned<&'t str>>> {
    ssa_name()
        .separated_by(just(Token::Comma))
        .collect()
        .boxed()
}
