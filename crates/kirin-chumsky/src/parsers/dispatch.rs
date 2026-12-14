//! Dispatch generated statement parsers by their leading keyword.
use crate::{BoxedParser, ParserError, Token, TokenInput};
use chumsky::{error::RichPattern, input::InputRef, label::LabelError, prelude::*};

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
#[doc(hidden)]
pub fn keyword_choice<'t, I: TokenInput<'t>, O: 't>(
    namespace: &[&'static str],
    select: fn(&str, Option<&str>, usize) -> Option<(usize, &'static [usize])>,
    parsers: Vec<BoxedParser<'t, I, O>>,
    tail: Vec<BoxedParser<'t, I, O>>,
) -> BoxedParser<'t, I, O> {
    let namespace = namespace.to_vec();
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
        let first = before.iter().copied().chain(selected);
        // Parse through or_not so Chumsky retains earlier failures when
        // an alternative is rejected. InputRef::parse otherwise takes them.
        for i in first {
            if let Some(value) = input.parse((&parsers[i]).or_not())? {
                return Ok(value);
            }
        }
        let rest = parsers
            .iter()
            .enumerate()
            .filter(|&(i, _)| Some(i) != selected && !before.contains(&i));
        for parser in rest.map(|(_, parser)| parser).chain(&tail) {
            if let Some(value) = input.parse(parser.or_not())? {
                return Ok(value);
            }
        }
        // Each alternative contributed its own diagnostics. No new
        // expectations belong to the dispatch itself.
        let cursor = input.cursor();
        Err(
            <Rich<Token> as LabelError<I, RichPattern<Token>>>::expected_found(
                [],
                None,
                input.span_since(&cursor),
            ),
        )
    })
    .boxed()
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
