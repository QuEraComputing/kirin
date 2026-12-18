//! Route a statement to the alternatives its head admits.
use super::routing::{Admission, MAX_PATH, StatementHead};
use crate::{BoxedParser, ParserError, Token, TokenInput};
use chumsky::{error::RichPattern, input::InputRef, label::LabelError, prelude::*};

use std::sync::OnceLock;

/// The earlier alternatives whose rejection routing remembers.
const MAX_SKIP: usize = 32;

type Factory<'t, I, O> = fn(&[&'static str]) -> BoxedParser<'t, I, O>;

/// What an alternative does with a statement head, or `None` if unknown.
#[doc(hidden)]
pub type Route = for<'a, 'b> fn(&'a StatementHead<'b>) -> Option<Admission>;

/// Ordered choice over `factories` that reads the statement's head first
/// and tries the first alternative whose route admits it. The parsers still
/// check every token, and the result is that of ordered choice.
///
/// Chumsky keeps the span and found token of the first error recorded at
/// the furthest position, and a failing `try_map` drops the errors recorded
/// before it (`erases`). An earlier alternative is skipped until the
/// selected one has run only when it rejects the head before the selected
/// one can fail, and erases nothing; the selected one must erase nothing
/// either. Every other earlier alternative, including one whose route is
/// unknown, runs first in declaration order. If the selected one fails, the
/// rest run in declaration order. Without a head or an admitting route,
/// every alternative runs in declaration order.
#[doc(hidden)]
pub fn routed_choice<'t, I: TokenInput<'t>, O: 't>(
    namespace: &[&'static str],
    routes: &[Route],
    factories: &[Factory<'t, I, O>],
) -> BoxedParser<'t, I, O> {
    assert_eq!(routes.len(), factories.len());
    // A small input may use only one operation from a large dialect.
    // Build each alternative on its first attempt, then reuse it for the
    // lifetime of this parser, including recovery after a failed match.
    let namespace = namespace.to_vec();
    let routes = routes.to_vec();
    let alternatives: Vec<_> = factories
        .iter()
        .map(|&make| (make, OnceLock::new()))
        .collect();
    custom::<_, I, _, ParserError<'t>>(move |input| {
        let start = input.save();
        let mut words = [""; MAX_PATH];
        let read = head(input, &mut words);
        input.rewind(start);
        let head =
            read.map(|(results, len)| StatementHead::new(results, &words[..len], &namespace));
        let n = alternatives.len();
        // Evaluate each route once, up to the first that admits the head,
        // and remember where each earlier non-erasing route rejects it.
        // Positions are small; an earlier route past `MAX_SKIP` always runs.
        let mut rejects_at = [u8::MAX; MAX_SKIP];
        let mut selected = None;
        if let Some(head) = &head {
            for (i, route) in routes.iter().enumerate() {
                match route(head) {
                    Some(Admission::Admits { fail, erases }) => {
                        selected = Some((i, fail, erases));
                        break;
                    }
                    Some(Admission::Rejects {
                        fail,
                        erases: false,
                    }) if i < MAX_SKIP => {
                        rejects_at[i] = u8::try_from(fail).unwrap_or(u8::MAX);
                    }
                    _ => {}
                }
            }
        }
        let skipped = |j: usize| match selected {
            Some((_, fail, false)) => rejects_at.get(j).is_some_and(|&f| usize::from(f) < fail),
            _ => false,
        };
        let first = selected.map_or(n, |(i, ..)| i);
        let order = (0..first)
            .filter(|&j| !skipped(j))
            .chain(selected.map(|(i, ..)| i))
            .chain((0..first).filter(|&j| skipped(j)))
            .chain(first + 1..n);
        // Parse through or_not so Chumsky retains earlier failures when
        // an alternative is rejected. InputRef::parse otherwise takes them.
        for i in order {
            let (make, cell) = &alternatives[i];
            let parser = cell.get_or_init(|| make(&namespace));
            if let Some(value) = input.parse(parser.or_not())? {
                return Ok(value);
            }
        }
        Err(no_match(input))
    })
    .boxed()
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

/// Read the number of result names and the dotted identifiers after them
/// into `words`. `None` if the result names are malformed, no identifier
/// follows them, a dot is not followed by an identifier, or the path is
/// longer than `words`.
fn head<'t, I: TokenInput<'t>>(
    input: &mut InputRef<'t, '_, I, ParserError<'t>>,
    words: &mut [&'t str; MAX_PATH],
) -> Option<(usize, usize)> {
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
    let mut len = 0;
    loop {
        let Some(Token::Identifier(word)) = input.next() else {
            return None;
        };
        *words.get_mut(len)? = word;
        len += 1;
        if !matches!(input.peek(), Some(Token::Dot)) {
            return Some((results, len));
        }
        input.next();
    }
}
