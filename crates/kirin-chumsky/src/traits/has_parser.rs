use std::fmt::Debug;

use chumsky::input::Stream;
use chumsky::prelude::*;
use kirin_lexer::Token;

use super::BoxedParser;
use super::source::SourceTokens;
use crate::ast::{Parsed, Region, RegionContent, RegionKind};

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
    /// Requirement: a derived parser for any statement with an optional
    /// variadic result-type clause requires its IR type to implement
    /// [`Placeholder`](kirin_ir::Placeholder), whatever this constant's
    /// value, because the flag is read when the parser runs, not when the
    /// derive expands its bounds. This includes `Call<T>`, `scf.if` and
    /// `scf.for`, so an IR type parsed through them must implement
    /// `Placeholder` even if it never opts in.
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
///
/// Each parse sees its own tokens with the bodies nested in them folded
/// away, so every token is read a constant number of times however deeply
/// it nests. Folding assumes braces delimit bodies; if a parse errors or a
/// folded group is not captured as a body, the source is parsed again
/// without folding, which is exact.
pub fn parse_ast<'t, L>(input: &'t str) -> Result<Parsed<'t, L::Output>, Vec<ParseError>>
where
    L: HasParser<'t>,
    L::Output: 't,
{
    let source = SourceTokens::new(input);
    let mut parsers = Parsers::default();
    parse_regions::<L>(&source, input.len(), true, &mut parsers)
        .or_else(|_| parse_regions::<L>(&source, input.len(), false, &mut parsers))
}

/// The parsers of one parse. Each is built on first use, then shared by the
/// root, every body, and both the folded and the exact pass.
pub(crate) struct Parsers<'t, O> {
    statement: Option<BoxedParser<'t, SliceInput<'t>, O>>,
    contents: Vec<(
        RegionKind,
        BoxedParser<'t, SliceInput<'t>, RegionContent<'t, O>>,
    )>,
}

impl<O> Default for Parsers<'_, O> {
    fn default() -> Self {
        Self {
            statement: None,
            contents: Vec::new(),
        }
    }
}

impl<'t, O: 't> Parsers<'t, O> {
    fn statement<L: HasParser<'t, Output = O>>(&mut self) -> &BoxedParser<'t, SliceInput<'t>, O> {
        self.statement.get_or_insert_with(L::parser)
    }

    fn content<L: HasParser<'t, Output = O>>(
        &mut self,
        kind: RegionKind,
    ) -> &BoxedParser<'t, SliceInput<'t>, RegionContent<'t, O>> {
        let index = match self.contents.iter().position(|(k, _)| *k == kind) {
            Some(index) => index,
            None => {
                let statement = self.statement::<L>().clone();
                let content = crate::parsers::statement_content(statement, kind);
                self.contents.push((kind, content));
                self.contents.len() - 1
            }
        };
        &self.contents[index].1
    }
}

/// Parse the source, folding nested bodies if `fold` holds. A folded group
/// that no statement captures fails the parse with no errors.
pub(crate) fn parse_regions<'t, L>(
    source: &SourceTokens<'t>,
    len: usize,
    fold: bool,
    parsers: &mut Parsers<'t, L::Output>,
) -> Result<Parsed<'t, L::Output>, Vec<ParseError>>
where
    L: HasParser<'t>,
    L::Output: 't,
{
    // Every folded group must be one of the regions the parse captured, or
    // lie inside one: a body that was kept whole only brace-counts the
    // groups in it, and its own parse folds them again. The regions of one
    // parse are disjoint, so the candidate is the last one starting at or
    // before the group; were they not, a miss only costs the exact parse.
    let check = |folded: &[SimpleSpan], captured: &[Region]| {
        let mut spans: Vec<_> = captured.iter().map(|r| r.span).collect();
        spans.sort_unstable_by_key(|span| span.start);
        let inside = |group: &SimpleSpan| {
            let after = spans.partition_point(|span| span.start <= group.start);
            after > 0 && group.end <= spans[after - 1].end
        };
        match folded.iter().all(inside) {
            true => Ok(()),
            false => Err(Vec::new()),
        }
    };
    let tokens = source.region(source.indices(0..len), fold);
    let root = parse_tokens(parsers.statement::<L>(), tokens.tokens, 0..len)?;
    let mut pending = Vec::new();
    L::regions(&root, &mut pending);
    check(&tokens.folded, &pending)?;
    // Regions are reached in an order that depends only on the statements.
    pending.reverse();
    let mut parsed = Parsed::new(root);
    while let Some(region) = pending.pop() {
        let mut range = region.span.start..region.span.end;
        let mut tokens = source.region(source.indices(range.clone()), fold);
        let mut yields = Vec::new();
        if let crate::ast::RegionKind::Ordered(tail) = region.kind {
            // The exit holds no braces, so folding leaves it in place.
            let Some((exit, names)) = crate::parsers::split_ordered_exit(&tokens.tokens, tail)
            else {
                let tail: Vec<String> = tail.iter().map(ToString::to_string).collect();
                return Err(vec![ParseError {
                    message: format!(
                        "expected `{}` and the yields to end the body",
                        tail.join(" ")
                    ),
                    span: SimpleSpan::from(range.end..range.end),
                }]);
            };
            range.end = tokens
                .tokens
                .get(exit)
                .map_or(range.end, |(_, span)| span.start);
            tokens.tokens.truncate(exit);
            yields = names;
        }
        let mut content = parse_tokens(parsers.content::<L>(region.kind), tokens.tokens, range)?;
        content.yields.extend(yields);
        let first = pending.len();
        for statement in &content.statements {
            L::regions(&statement.statement.value, &mut pending);
        }
        check(&tokens.folded, &pending[first..])?;
        pending[first..].reverse();
        parsed.insert(&region, content);
    }
    Ok(parsed)
}

/// The tokens of one parse, positioned in the whole source.
type SliceInput<'t> = chumsky::input::MappedInput<
    Token<'t>,
    SimpleSpan,
    Stream<std::vec::IntoIter<(Token<'t>, SimpleSpan)>>,
    fn((Token<'t>, SimpleSpan)) -> (Token<'t>, SimpleSpan),
>;

/// Run `parser` over `tokens`, which end at `end`.
fn parse_tokens<'t, O>(
    parser: &BoxedParser<'t, SliceInput<'t>, O>,
    tokens: Vec<(Token<'t>, SimpleSpan)>,
    range: std::ops::Range<usize>,
) -> Result<O, Vec<ParseError>> {
    let eoi = SimpleSpan::from(range.end..range.end);
    let identity: fn((Token<'t>, SimpleSpan)) -> (Token<'t>, SimpleSpan) = |pair| pair;
    let stream = Stream::from_iter(tokens).map(eoi, identity);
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
        let source = SourceTokens::new(input);
        let tokens = source.tokens(source.indices(0..input.len())).to_vec();
        // The keyword may carry wrapper namespaces, as in `ns.kernel @f`.
        let name = crate::any_identifier()
            .separated_by(just(Token::Dot))
            .at_least(1)
            .ignore_then(crate::symbol())
            .map(|symbol| symbol.name)
            .then_ignore(any().repeated())
            .boxed();
        let name = parse_tokens(&name, tokens, 0..input.len())?;
        Ok((name, parse_ast::<L>(input)?))
    }
}
