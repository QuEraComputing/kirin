use std::fmt::Debug;

use chumsky::input::Stream;
use chumsky::prelude::*;
use kirin_lexer::{Token, lex_source};

use super::BoxedParser;
use crate::ast::{Parsed, Region};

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
/// A statement language's parser parses one statement. Its bodies are
/// [`Region`]s, which [`parse_ast`] parses afterwards with the same parser.
pub trait HasParser<'t> {
    /// The output type of the parser.
    type Output: Clone + PartialEq + Debug;

    /// Whether a statement may omit its result types when this is its IR
    /// type. Off by default; an IR type opts in by setting it to `true`.
    ///
    /// The omitted types are [`Placeholder::placeholder()`], the same value
    /// used for every other result written without a type, so an inference
    /// pass finds them all by one value. A placeholder is printed like any
    /// type, so pick one that is distinct from real types (an "unknown"
    /// element) and run inference before printing, or a printed placeholder
    /// reads back as a declared type.
    ///
    /// Scope: this is decided per IR type, so it holds for every dialect,
    /// language and stage using the type, including wrapped dialects such as
    /// `Call<T>`. Only an *optional* variadic result clause can be omitted,
    /// e.g. `%a, %b = many` for `$many[ -> {results:type}]`; a present clause
    /// must still list one type per name, and required clauses (including a
    /// single result's `-> {res:type}`) are unaffected. A wrapper type that
    /// forwards [`parser`](Self::parser) to another type must forward this
    /// constant too, or it falls back to `false`.
    ///
    /// [`Placeholder::placeholder()`]: kirin_ir::Placeholder::placeholder
    const INFER_RESULT_TYPES: bool = false;

    /// Returns a parser for this type.
    fn parser<I>() -> BoxedParser<'t, I, Self::Output>
    where
        I: TokenInput<'t>;

    /// Add the regions of `output` that [`parse_ast`] still has to parse.
    /// Only a statement language has any.
    fn regions(_output: &Self::Output, _regions: &mut Vec<Region>) {}
}

/// A parsed statement that may own bodies.
pub trait HasRegions {
    /// Add every region of this statement, in field order.
    fn regions(&self, regions: &mut Vec<Region>);
}

/// Parse one statement of a dialect, which may be wrapped in a language.
///
/// The parser does not parse the statements of its bodies; it captures them
/// as [`Region`]s. A host's parser is a choice over the parsers of the
/// dialects it wraps, and every region is parsed with the outermost
/// language, so a body can contain any statement of the host.
pub trait HasDialectParser<'t>: Sized {
    type Output: Clone + PartialEq + Debug + HasRegions;

    /// Parse one statement whose keyword carries the wrapper `namespace`.
    fn namespaced_parser<I>(namespace: &[&'static str]) -> BoxedParser<'t, I, Self::Output>
    where
        I: TokenInput<'t>;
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

/// Parse a source string with the given parser. For a statement language,
/// parse the root statement, then every region beneath it with an explicit
/// worklist, so nesting depth costs heap rather than stack.
pub fn parse_ast<'t, L>(input: &'t str) -> Result<Parsed<'t, L::Output>, Vec<ParseError>>
where
    L: HasParser<'t>,
    L::Output: 't,
{
    let tokens: Vec<(Token<'t>, SimpleSpan)> = lex_source(input)
        .map(|(token, span)| (token, SimpleSpan::from(span)))
        .collect();
    let root = parse_tokens(L::parser(), &tokens, 0..input.len())?;
    let mut pending = Vec::new();
    L::regions(&root, &mut pending);
    // Regions are reached in an order that depends only on the statements.
    pending.reverse();
    let mut parsed = Parsed::new(root);
    while let Some(region) = pending.pop() {
        let content = parse_tokens(
            crate::parsers::region_content::<_, L>(region.kind),
            &tokens,
            region.span.start..region.span.end,
        )?;
        let first = pending.len();
        for statement in &content.statements {
            L::regions(&statement.statement.value, &mut pending);
        }
        pending[first..].reverse();
        parsed.insert(&region, content);
    }
    Ok(parsed)
}

/// The tokens of one region, positioned in the whole source.
type SliceInput<'t> = chumsky::input::MappedInput<
    Token<'t>,
    SimpleSpan,
    Stream<std::vec::IntoIter<(Token<'t>, SimpleSpan)>>,
    fn((Token<'t>, SimpleSpan)) -> (Token<'t>, SimpleSpan),
>;

/// Run `parser` over the tokens inside `range` of the source.
fn parse_tokens<'t, O>(
    parser: BoxedParser<'t, SliceInput<'t>, O>,
    tokens: &[(Token<'t>, SimpleSpan)],
    range: std::ops::Range<usize>,
) -> Result<O, Vec<ParseError>> {
    // Tokens are ordered by position, so a region's tokens are a slice.
    let from = tokens.partition_point(|(_, span)| span.start < range.start);
    let to = tokens.partition_point(|(_, span)| span.start < range.end);
    let eoi = SimpleSpan::from(range.end..range.end);
    let identity: fn((Token<'t>, SimpleSpan)) -> (Token<'t>, SimpleSpan) = |pair| pair;
    let stream = Stream::from_iter(tokens[from..to].to_vec()).map(eoi, identity);
    parser.parse(stream).into_result().map_err(|errors| {
        errors
            .into_iter()
            .map(|e| ParseError {
                message: e.to_string(),
                span: *e.span(),
            })
            .collect()
    })
}

/// A standalone definition with a leading keyword and function symbol, such
/// as `kernel @f(..) { .. }` or `ns.kernel @f(..)`. The dialect still parses
/// the complete statement, including its name projection.
pub struct FunctionDefinition<L>(std::marker::PhantomData<L>);

impl<L> FunctionDefinition<L> {
    /// Parse the definition, returning its symbol separately for the program
    /// to register.
    pub fn parse<'t>(input: &'t str) -> Result<(&'t str, Parsed<'t, L::Output>), Vec<ParseError>>
    where
        L: HasParser<'t>,
        L::Output: 't,
    {
        let tokens: Vec<(Token<'t>, SimpleSpan)> = lex_source(input)
            .map(|(token, span)| (token, SimpleSpan::from(span)))
            .collect();
        // The keyword may carry wrapper namespaces, as in `ns.kernel @f`.
        let name = crate::any_identifier()
            .separated_by(just(Token::Dot))
            .at_least(1)
            .ignore_then(crate::symbol())
            .map(|symbol| symbol.name)
            .then_ignore(any().repeated())
            .boxed();
        let name = parse_tokens(name, &tokens, 0..input.len())?;
        Ok((name, parse_ast::<L>(input)?))
    }
}
