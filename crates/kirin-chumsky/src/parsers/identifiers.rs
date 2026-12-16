use crate::ast::*;
use crate::traits::*;
use chumsky::prelude::*;
use kirin_lexer::Token;

/// Parses a specific identifier keyword.
///
/// # Example
///
/// ```ignore
/// let add_kw = identifier("add"); // matches "add" exactly
/// ```
pub fn identifier<'t, I>(name: &'t str) -> impl Parser<'t, I, Spanned<&'t str>, ParserError<'t>>
where
    I: TokenInput<'t>,
{
    select! { Token::Identifier(id) = e if id == name => Spanned {
        value: id,
        span: e.span(),
    }}
    .labelled(format!("identifier '{}'", name))
}

/// Parses any identifier.
pub fn any_identifier<'t, I>() -> impl Parser<'t, I, Spanned<&'t str>, ParserError<'t>>
where
    I: TokenInput<'t>,
{
    select! { Token::Identifier(id) = e => Spanned {
        value: id,
        span: e.span(),
    }}
    .labelled("identifier")
}

/// Parses a symbol (prefixed with `@`).
///
/// # Example
///
/// ```ignore
/// let sym = symbol(); // matches "@foo", returns SymbolName { name: "foo", span: ... }
/// ```
pub fn symbol<'t, I>() -> impl Parser<'t, I, SymbolName<'t>, ParserError<'t>>
where
    I: TokenInput<'t>,
{
    select! { Token::Symbol(sym) = e => SymbolName {
        name: sym,
        span: e.span(),
    }}
    .labelled("symbol")
}

/// Match a handwritten statement keyword under the enclosing wrapper namespace.
pub fn namespaced_keyword<'t, I: TokenInput<'t>>(
    namespace: &[&'static str],
    keyword: &'static str,
) -> BoxedParser<'t, I, ()> {
    let mut parser = identifier(keyword).ignored().boxed();
    for &part in namespace.iter().rev() {
        parser = identifier(part)
            .then_ignore(just(Token::Dot))
            .ignore_then(parser)
            .boxed();
    }
    parser
}
