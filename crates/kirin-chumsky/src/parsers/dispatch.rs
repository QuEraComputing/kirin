//! Dispatch generated statement parsers by their leading keyword.
use crate::{BoxedParser, ParserError, Token, TokenInput};
use chumsky::{error::RichPattern, input::InputRef, label::LabelError, prelude::*};

use std::sync::OnceLock;

type Factory<'t, I, O> = fn(&[&'static str]) -> BoxedParser<'t, I, O>;

/// What `select` reads ahead of a statement: its keyword, the identifier
/// after a dot following it, and the number of result names.
type Head<'t> = (&'t str, Option<&'t str>, usize);

/// Read the result names, the namespace and the keyword, then try the
/// first variant that can match them. The actual parser still checks every
/// token. Keep ordered choice for ambiguous prefixes, overloaded statements
/// and diagnostic recovery.
///
/// `select` returns the variant and the earlier variants that must run
/// before it, in declaration order. A failed parse records its errors, and
/// Chumsky keeps the span and found token of the first error recorded at the
/// furthest position; a failing `try_map` also discards the errors recorded
/// before it. An earlier variant is skipped only when it fails at the
/// keyword, before the selected variant can stop, and discards nothing, so
/// errors come out as if the alternatives ran in declaration order. If the
/// selected variant fails, the others run in declaration order. Without a
/// candidate, every alternative runs in declaration order.
///
/// `factories` holds the `keyword_count` variants, then the tail.
#[doc(hidden)]
pub fn keyword_choice<'t, I: TokenInput<'t>, O: 't>(
    namespace: &[&'static str],
    keyword_count: usize,
    select: fn(&str, Option<&str>, usize) -> Option<(usize, &'static [usize])>,
    factories: &[Factory<'t, I, O>],
) -> BoxedParser<'t, I, O> {
    // A small input may use only one operation from a large dialect.
    // Build each alternative on its first attempt, then reuse it for the
    // lifetime of this parser, including recovery after a failed match.
    let namespace = namespace.to_vec();
    let alternatives: Vec<_> = factories
        .iter()
        .map(|&make| (make, OnceLock::new()))
        .collect();
    custom::<_, I, _, ParserError<'t>>(move |input| {
        let start = input.save();
        let selected = head(input, &namespace).and_then(|(key, suffix, n)| select(key, suffix, n));
        input.rewind(start);
        // Without a candidate, every alternative runs in declaration order:
        // ordered choice records the run's failures before a later
        // alternative runs, and they can lie beyond where that one stops.
        // Probing the tail first would also parse it twice per wrapper level.
        let (selected, before) = match selected {
            Some((i, before)) => (Some(i), before),
            None => (None, &[][..]),
        };
        let (parsers, tail) = alternatives.split_at(keyword_count);
        let first = before.iter().chain(&selected).map(|&i| &parsers[i]);
        let rest = parsers
            .iter()
            .enumerate()
            .filter(|&(i, _)| Some(i) != selected && !before.contains(&i))
            .map(|(_, alternative)| alternative);
        // Parse through or_not so Chumsky retains earlier failures when
        // an alternative is rejected. InputRef::parse otherwise takes them.
        for (make, cell) in first.chain(rest).chain(tail) {
            let parser = cell.get_or_init(|| make(&namespace));
            if let Some(value) = input.parse(parser.or_not())? {
                return Ok(value);
            }
        }
        Err(no_match(input))
    })
    .boxed()
}

/// Construct the fallback parsers together when first needed.
#[doc(hidden)]
pub fn deferred_choice<'t, I: TokenInput<'t>, O: 't, P: Parser<'t, I, O, ParserError<'t>> + 't>(
    namespace: &[&'static str],
    make: fn(&[&'static str]) -> P,
) -> impl Parser<'t, I, O, ParserError<'t>> + use<'t, I, O, P> {
    let namespace = namespace.to_vec();
    let cell = OnceLock::new();
    custom::<_, I, _, ParserError<'t>>(move |input| {
        let parser = cell.get_or_init(|| make(&namespace));
        input.parse(parser.or_not())?.ok_or_else(|| no_match(input))
    })
}

// The alternatives contributed their own diagnostics through or_not.
// No new expectations belong to the dispatch itself.
fn no_match<'t, I: TokenInput<'t>>(
    input: &mut InputRef<'t, '_, I, ParserError<'t>>,
) -> Rich<'t, Token<'t>> {
    let cursor = input.cursor();
    <Rich<Token> as LabelError<I, RichPattern<Token>>>::expected_found(
        [],
        None,
        input.span_since(&cursor),
    )
}

/// Read the head of a statement, or `None` if no keyword variant under
/// `namespace` can parse it: the result names are malformed, or the
/// namespace or the keyword is missing.
fn head<'t, I: TokenInput<'t>>(
    input: &mut InputRef<'t, '_, I, ParserError<'t>>,
    namespace: &[&str],
) -> Option<Head<'t>> {
    let mut results = 0;
    if matches!(input.peek(), Some(Token::SSAValue(_))) {
        loop {
            input.next();
            results += 1;
            match input.next() {
                Some(Token::Comma) if matches!(input.peek(), Some(Token::SSAValue(_))) => {}
                Some(Token::Equal) => break,
                _ => return None,
            }
        }
    }
    for part in namespace {
        if !matches!(input.next(), Some(Token::Identifier(id)) if id == *part) {
            return None;
        }
        if !matches!(input.next(), Some(Token::Dot)) {
            return None;
        }
    }
    let Some(Token::Identifier(keyword)) = input.next() else {
        return None;
    };
    let suffix = match (input.next(), input.next()) {
        (Some(Token::Dot), Some(Token::Identifier(suffix))) => Some(suffix),
        _ => None,
    };
    Some((keyword, suffix, results))
}
