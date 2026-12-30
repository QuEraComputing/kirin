use crate::ast::*;
use crate::traits::*;
use chumsky::{error::RichPattern, prelude::*, util::MaybeRef};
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
    // Chumsky converts the label each time this parser fails at its start,
    // including alternatives that are later discarded, so the label is the
    // expected token itself: building and converting it never allocates.
    .labelled(RichPattern::Token(MaybeRef::Val(Token::Identifier(name))))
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
        for (source, span, message, keyword) in [
            ("wrong.add", 0..5, "found 'wrong' expected 'arith'", "arith"),
            ("arith.sub", 6..9, "found 'sub' expected 'add'", "add"),
            ("arith.", 6..6, "found end of input expected 'add'", "add"),
        ] {
            let errors = namespaced_keyword(&["arith"], "add")
                .parse(token_stream(source))
                .into_errors();
            assert_eq!(errors[0].span().into_range(), span);
            assert_eq!(errors[0].to_string(), message);
            // A failed keyword reports the expected token, not a formatted
            // label, so failing alternatives stay free of allocation.
            let expected: Vec<_> = errors[0].expected().collect();
            assert!(
                matches!(
                    expected[..],
                    [RichPattern::Token(token)] if **token == Token::Identifier(keyword)
                ),
                "{expected:?}"
            );
        }
    }
}
