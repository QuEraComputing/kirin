use crate::ast::*;
use crate::traits::*;
use chumsky::{error::RichPattern, prelude::*};
use kirin_lexer::Token;

// Chumsky converts the label to a pattern only when reporting an error.
#[derive(Clone, Copy)]
struct KeywordLabel<'a>(&'a str);

impl<'t> From<KeywordLabel<'_>> for RichPattern<'t, Token<'t>> {
    fn from(label: KeywordLabel<'_>) -> Self {
        format!("identifier '{}'", label.0).into()
    }
}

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
    .labelled(KeywordLabel(name))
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

#[cfg(test)]
mod tests {
    use super::*;
    use kirin_test_utils::parser::token_stream;

    #[test]
    fn keyword_errors_keep_their_labels_and_spans() {
        for (source, span, message) in [
            (
                "wrong.add",
                0..5,
                "found 'wrong' expected identifier 'arith'",
            ),
            ("arith.sub", 6..9, "found 'sub' expected identifier 'add'"),
            (
                "arith.",
                6..6,
                "found end of input expected identifier 'add'",
            ),
        ] {
            let errors = namespaced_keyword(&["arith"], "add")
                .parse(token_stream(source))
                .into_errors();
            assert_eq!(errors[0].span().into_range(), span);
            assert_eq!(errors[0].to_string(), message);
        }
    }
}
