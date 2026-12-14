//! Comma-separated names at ordered statement boundaries.
use super::ssa_name;
use crate::{HasParser, ParserError, SSAValue, Spanned, Token, TokenInput};
use chumsky::prelude::*;

/// Parse a nonempty list of untyped result names followed by `=`.
pub fn result_name_list<'t, I>() -> impl Parser<'t, I, Vec<Spanned<&'t str>>, ParserError<'t>>
where
    I: TokenInput<'t>,
{
    let name = ssa_name();
    let comma = just(Token::Comma).or_not();
    custom::<_, I, _, ParserError<'t>>(move |input| {
        let mut names = vec![input.parse(&name)?];
        // Parsing the optional comma, rather than peeking, reports `,` as
        // an alternative when the list ends.
        loop {
            let before = input.save();
            if input.parse(&comma)?.is_none() {
                break;
            }
            // Keep the missing name's diagnostic at its original position.
            // A result list, unlike an operand list, has no trailing comma.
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
    let name = ssa_name();
    let annotation = just(Token::Colon).ignore_then(T::parser()).or_not();
    let colon = just(Token::Colon).or_not();
    let comma = just(Token::Comma).or_not();
    let results = result_name_list().not().or_not();
    custom::<_, I, _, ParserError<'t>>(move |input| {
        let mut values = Vec::new();
        let mut start = input.save();
        let mut keep = 0;
        loop {
            if !matches!(input.peek(), Some(Token::SSAValue(_))) {
                // No operand here: report the expected SSA value.
                input.check((&name).or_not())?;
                break;
            }
            let name = input.parse(&name)?;
            let ty = if matches!(input.peek(), Some(Token::Colon)) {
                input.parse(&annotation)?
            } else {
                None
            };
            let typed = ty.is_some();
            values.push(SSAValue { name, ty });
            match input.peek() {
                Some(Token::Comma) => {
                    input.skip();
                    if typed {
                        start = input.save();
                        keep = values.len();
                    }
                }
                Some(Token::Equal) if ends_statement && !typed => {
                    input.rewind(start);
                    values.truncate(keep);
                    // Report the result names that end the operands.
                    input.check(&results)?;
                    break;
                }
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
    use kirin_test_utils::{parse_tokens, parser::token_stream};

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
    fn invalid_annotation_keeps_the_type_error() {
        let errors = ssa_values::<_, i32>(true)
            .parse(token_stream("%a: wrong"))
            .into_errors();
        assert_eq!(errors[0].span().into_range(), 4..9);
    }
}
