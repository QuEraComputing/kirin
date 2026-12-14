//! Comma-separated names at ordered statement boundaries.
use super::ssa_name;
use crate::{HasParser, ParserError, SSAValue, Spanned, Token, TokenInput};
use chumsky::prelude::*;
use smallvec::SmallVec;

/// Parse a nonempty list of untyped result names followed by `=`.
pub fn result_name_list<'t, I>() -> impl Parser<'t, I, Vec<Spanned<&'t str>>, ParserError<'t>>
where
    I: TokenInput<'t>,
{
    ssa_name()
        .separated_by(just(Token::Comma))
        .at_least(1)
        .collect::<Vec<_>>()
        .then_ignore(just(Token::Equal))
        .labelled("result name list")
}

/// Derived parsers consume this prefix while constructing AST fields.
/// Keep a single name inline. At `=` the list is complete, so we need no
/// speculative comma error. Otherwise retain the diagnostic of
/// [`result_name_list`], including a missing name after a comma.
#[doc(hidden)]
pub fn result_prefix<'t, I: TokenInput<'t>>()
-> impl Parser<'t, I, SmallVec<[Spanned<&'t str>; 1]>, ParserError<'t>> {
    let name = ssa_name();
    custom::<_, I, _, ParserError<'t>>(move |input| {
        let first = if let Some(Token::SSAValue(value)) = input.peek() {
            let before = input.cursor();
            input.skip();
            Spanned {
                value,
                span: input.span_since(&before),
            }
        } else {
            input.parse(&name)?
        };
        let mut names = SmallVec::from_buf([first]);
        loop {
            match input.peek() {
                Some(Token::Equal) => break,
                Some(Token::Comma) => {}
                _ => {
                    input.check(just(Token::Comma).or_not())?;
                    break;
                }
            }
            let before = input.save();
            input.skip();
            let Some(next) = input.parse((&name).or_not())? else {
                input.rewind(before);
                break;
            };
            names.push(next);
        }
        Ok(names)
    })
    .then_ignore(just(Token::Equal))
    .labelled("result name list")
}

/// Parse operands with optional types and an optional trailing comma.
/// At a statement boundary, a consecutive run of untyped names followed by
/// `=` belongs to the next statement. Save only the start of that run. A
/// negative lookahead at each operand would reparse every suffix.
///
/// The loop decides by peeking, which records no expected tokens. Where it
/// stops, it replays the failing parser the combinator form would have run
/// last, so diagnostics match `ssa_value` separated by commas behind a
/// `result_name_list().not()` guard.
pub fn ssa_values<'t, I: TokenInput<'t>, T: HasParser<'t>>(
    ends_statement: bool,
) -> impl Parser<'t, I, Vec<SSAValue<'t, T::Output>>, ParserError<'t>> {
    ssa_values_before::<I, T>(ends_statement, None)
}

/// The derive can prove the next literal will consume the delimiter. Avoid
/// preparing a missing annotation or comma error at a known good boundary.
/// With any other token, retain the full diagnostics of the public parser.
#[doc(hidden)]
pub fn ssa_values_before<'t, I: TokenInput<'t>, T: HasParser<'t>>(
    ends_statement: bool,
    delimiter: Option<Token<'t>>,
) -> impl Parser<'t, I, Vec<SSAValue<'t, T::Output>>, ParserError<'t>> {
    let name = ssa_name();
    let annotation = just(Token::Colon).ignore_then(T::parser()).or_not();
    let colon = just(Token::Colon).or_not();
    let comma = just(Token::Comma).or_not();
    custom::<_, I, _, ParserError<'t>>(move |input| {
        let mut values = Vec::new();
        let mut start = input.save();
        let mut keep = 0;
        loop {
            let before = input.cursor();
            let token = input.peek();
            let Some(Token::SSAValue(value)) = token else {
                if delimiter.is_none() || token != delimiter {
                    input.check((&name).or_not())?;
                }
                break;
            };
            // A matched name records no diagnostics, so take it directly.
            input.skip();
            let name = Spanned {
                value,
                span: input.span_since(&before),
            };
            let mut next = input.peek();
            let ty = if matches!(next, Some(Token::Colon)) {
                let ty = input.parse(&annotation)?;
                next = input.peek();
                ty
            } else {
                None
            };
            let typed = ty.is_some();
            // Zero operands need no storage. Reserve room for unary and
            // binary operations before falling back to geometric growth.
            if values.is_empty() {
                values.reserve_exact(2);
            }
            values.push(SSAValue { name, ty });
            match next {
                Some(Token::Comma) => {
                    input.skip();
                    if typed {
                        start = input.save();
                        keep = values.len();
                    }
                }
                Some(Token::Equal) if ends_statement && !typed => {
                    input.rewind(start);
                    // Report the result names that end the operands, as the
                    // guard `result_name_list().not()` would. The run is
                    // already known to be a result name list, so the guard
                    // skips its names, commas and `=` instead of reparsing
                    // them: a run of `k` names is `2k` tokens.
                    let run = 2 * (values.len() - keep);
                    values.truncate(keep);
                    let skip_run = custom(move |input| {
                        (0..run).for_each(|_| input.skip());
                        Ok(())
                    });
                    input.check(skip_run.not().or_not())?;
                    break;
                }
                next if delimiter.is_some() && next == delimiter => break,
                next => {
                    // Report the annotation and comma that could continue.
                    if !typed && !matches!(next, Some(Token::Colon)) {
                        input.check(&colon)?;
                    }
                    input.check(&comma)?;
                    break;
                }
            }
        }
        Ok(values)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssa_value;
    use kirin_test_utils::{parse_tokens, parser::token_stream};

    #[test]
    fn inline_and_spilled_result_names_keep_spans() {
        let one = parse_tokens!("%out =", result_prefix()).unwrap();
        assert!(!one.spilled());
        assert_eq!(one[0].span.into_range(), 0..4);
        let source = format!("{}%last =", "%a, ".repeat(511));
        let many = parse_tokens!(&source, result_prefix()).unwrap();
        assert_eq!(many.len(), 512);
        assert_eq!(many[511].value, "last");
        assert_eq!(&source[many[511].span.into_range()], "%last");
    }

    #[test]
    fn result_prefix_reports_what_result_name_list_reports() {
        let alphabet = ["%a", ",", "=", ":", "x"];
        let mut sources = vec![String::new()];
        for _ in 0..5 {
            let longer: Vec<_> = sources
                .iter()
                .flat_map(|s| alphabet.iter().map(move |t| format!("{s} {t}")))
                .collect();
            sources.extend(longer);
        }
        for source in &sources {
            let report = |errors: Vec<Rich<'_, Token<'_>>>| {
                errors
                    .iter()
                    .map(|e| (e.span().into_range(), e.to_string()))
                    .collect::<Vec<_>>()
            };
            let (list, list_errors) = result_name_list()
                .parse(token_stream(source))
                .into_output_errors();
            let (prefix, prefix_errors) = result_prefix()
                .parse(token_stream(source))
                .into_output_errors();
            assert_eq!(list, prefix.map(SmallVec::into_vec), "{source}");
            assert_eq!(report(list_errors), report(prefix_errors), "{source}");
        }
    }

    #[test]
    fn public_result_name_list_returns_every_name() {
        let one = parse_tokens!("%out =", result_name_list()).unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].value, "out");
        assert_eq!(one[0].span.into_range(), 0..4);
        let two = parse_tokens!("%a, %b =", result_name_list()).unwrap();
        assert_eq!(two.len(), 2);
        assert_eq!(two[1].value, "b");
        assert_eq!(two[1].span.into_range(), 4..6);
    }

    #[test]
    fn required_delimiter_preserves_operand_values_and_diagnostics() {
        for source in [
            ")",
            "%x)",
            "%x,)",
            "%x, %y: 2)",
            "%x, %y =",
            "%x: wrong)",
            "%x %y)",
            "%x: 2",
            "%x,",
            "%x) extra",
        ] {
            let reference = ssa_values::<_, i32>(true)
                .then_ignore(just(Token::RParen))
                .parse(token_stream(source))
                .into_output_errors();
            let delimited = ssa_values_before::<_, i32>(true, Some(Token::RParen))
                .then_ignore(just(Token::RParen))
                .parse(token_stream(source))
                .into_output_errors();
            assert_eq!(delimited, reference, "{source}");
        }
    }

    #[test]
    fn long_operand_lists_preserve_annotations_and_error_positions() {
        let source = format!("{}%last: 42", "%a, ".repeat(511));
        let values = parse_tokens!(&source, ssa_values::<_, i32>(true)).unwrap();
        assert_eq!(values.len(), 512);
        assert_eq!(values[511].ty, Some(42));
        assert_eq!(&source[values[511].name.span.into_range()], "%last");
        let bad = source.replace("42", "wrong");
        let errors = ssa_values::<_, i32>(true)
            .parse(token_stream(&bad))
            .into_errors();
        assert_eq!(&bad[errors[0].span().into_range()], "wrong");
    }

    #[test]
    fn only_the_last_untyped_run_can_be_result_names() {
        let parser = ssa_values::<_, i32>(true).then(result_name_list());
        let (values, results) = parse_tokens!("%x, %y: 1, %a, %b =", parser).unwrap();
        assert_eq!(values.len(), 2);
        assert_eq!(values[0].name.value, "x");
        assert_eq!(values[1].ty, Some(1));
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].value, "a");
        assert_eq!(results[1].value, "b");
    }

    #[test]
    fn trailing_comma_allowed_only_for_operands() {
        let values = parse_tokens!("%x, %y,", ssa_values::<_, i32>(true)).unwrap();
        assert_eq!(values.len(), 2);
        let errors = result_name_list()
            .parse(token_stream("%a, ="))
            .into_errors();
        assert_eq!(errors[0].span().into_range(), 4..5);
        assert!(errors[0].to_string().contains("SSA value"));
    }

    #[test]
    fn a_rewound_run_reports_what_the_guard_reports() {
        // The rewind skips the result names instead of reparsing them. The
        // guard's error, its span over the whole run and its merge with an
        // earlier alternative at the run start must stay the same.
        let guard = result_name_list()
            .not()
            .ignore_then(ssa_value::<_, i32>())
            .separated_by(just(Token::Comma))
            .allow_trailing()
            .collect::<Vec<_>>();
        let report = |result: ParseResult<_, Rich<'_, Token<'_>>>| {
            let errors: Vec<_> = result
                .errors()
                .map(|e| (e.span().into_range(), format!("{e:?}")))
                .collect();
            (format!("{:?}", result.into_output()), errors)
        };
        for src in ["%a =", "%a, %b, %c =", "%x: 1, %a, %b =", "%x, %y: 2, %a ="] {
            let before = just(Token::Colon).or_not();
            let after = just(Token::Dollar);
            let operands = (&before)
                .ignore_then(ssa_values::<_, i32>(true))
                .then_ignore(&after);
            let expected = (&before).ignore_then(&guard).then_ignore(&after);
            assert_eq!(
                report(operands.parse(token_stream(src))),
                report(expected.parse(token_stream(src))),
                "{src}"
            );
        }
    }

    #[test]
    fn invalid_annotation_keeps_the_type_error() {
        let errors = ssa_values::<_, i32>(true)
            .parse(token_stream("%a: wrong"))
            .into_errors();
        assert_eq!(errors[0].span().into_range(), 4..9);
    }
}
