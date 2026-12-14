use std::fmt::Debug;

use chumsky::input::Stream;
use chumsky::prelude::*;
use kirin_lexer::{Token, lex_source};

use super::BoxedParser;

/// An alias for token input types used in Kirin Chumsky parsers.
pub trait TokenInput<'t>:
    chumsky::input::ValueInput<'t, Token = Token<'t>, Span = SimpleSpan>
{
}

impl<'t, I> TokenInput<'t> for I where
    I: chumsky::input::ValueInput<'t, Token = Token<'t>, Span = SimpleSpan>
{
}

/// A parser for a value or a complete statement language.
///
/// Nested ASTs can rely on the output's trait guarantees without requiring
/// Rust to prove those same bounds recursively for the enclosing language.
pub trait HasParser<'t> {
    /// The output type of the parser.
    type Output: Clone + PartialEq + Debug;

    /// Returns a parser for this type.
    fn parser<I>() -> BoxedParser<'t, I, Self::Output>
    where
        I: TokenInput<'t>;
}

/// Parse a statement in an enclosing language. Nested bodies receive the
/// host's recursive parser, so they can contain any host statement.
pub trait HasDialectParser<'t>: Sized {
    type Output<L>: Clone + PartialEq + Debug
    where
        L: HasParser<'t> + 't;

    fn recursive_parser<I, L>(
        language: super::RecursiveParser<'t, I, L::Output>,
    ) -> BoxedParser<'t, I, Self::Output<L>>
    where
        I: TokenInput<'t>,
        L: HasParser<'t> + 't,
    {
        Self::namespaced_parser::<I, L>(language, &[])
    }

    fn namespaced_parser<I, L>(
        language: super::RecursiveParser<'t, I, L::Output>,
        namespace: &[&'static str],
    ) -> BoxedParser<'t, I, Self::Output<L>>
    where
        I: TokenInput<'t>,
        L: HasParser<'t> + 't;
}

/// A parse error with location information.
#[derive(Debug, Clone)]
#[must_use]
pub struct ParseError {
    pub message: String,
    pub span: SimpleSpan,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "error at {}..{}: {}",
            self.span.start, self.span.end, self.message
        )
    }
}

impl std::error::Error for ParseError {}

/// Parses a source string into an AST using the given language's parser.
pub fn parse_ast<'t, L>(input: &'t str) -> Result<L::Output, Vec<ParseError>>
where
    L: HasParser<'t>,
{
    let tokens = lex_source(input).map(|(token, span)| (token, SimpleSpan::from(span)));

    let eoi = SimpleSpan::from(input.len()..input.len());
    let stream = Stream::from_iter(tokens).map(eoi, |(t, s)| (t, s));
    let result = L::parser().parse(stream);

    match result.into_result() {
        Ok(ast) => Ok(ast),
        Err(errors) => Err(errors
            .into_iter()
            .map(|e| ParseError {
                message: e.to_string(),
                span: *e.span(),
            })
            .collect()),
    }
}

/// Parse a standalone definition with a leading keyword and function symbol.
/// The dialect still parses the complete statement, including its name
/// projection. Return the symbol separately for registration by the program.
pub struct FunctionDefinition<L>(std::marker::PhantomData<L>);

impl<'t, L: HasParser<'t> + 't> HasParser<'t> for FunctionDefinition<L> {
    type Output = (&'t str, L::Output);
    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Output> {
        // The keyword may carry wrapper namespaces, as in `ns.kernel @f`.
        crate::any_identifier()
            .separated_by(just(Token::Dot))
            .at_least(1)
            .ignore_then(crate::symbol())
            .map(|symbol| symbol.name)
            .rewind()
            .then(L::parser())
            .boxed()
    }
}
