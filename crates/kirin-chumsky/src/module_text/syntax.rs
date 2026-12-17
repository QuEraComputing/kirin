use chumsky::prelude::*;

use crate::{BoxedParser, HasParser, SymbolName, Token, TokenInput, identifier, symbol};

/// Only the container syntax is parsed here. Member spans are handed to the
/// dialect's existing statement parser, including any nested body syntax.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ModuleText<'t> {
    pub name: Option<SymbolName<'t>>,
    pub members: Vec<(Option<SymbolName<'t>>, SimpleSpan)>,
}

impl<'t> HasParser<'t> for ModuleText<'t> {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        // A bracketed group keeps semicolons inside bodies, tuples, and lists
        // from splitting a member. Its brackets are paired with a stack on
        // the heap, so nesting needs no recursion. The group stops before a
        // closer of the wrong kind or the end of input, where nothing in a
        // member can continue, so the error is reported there. The lexer
        // already handles strings and comments.
        let closer = |token: &Token<'_>| match token {
            Token::LBrace => Some(Token::RBrace),
            Token::LParen => Some(Token::RParen),
            Token::LBracket => Some(Token::RBracket),
            _ => None,
        };
        let open = move |token: &Token<'_>| closer(token).is_some();
        let close =
            |token: &Token<'_>| matches!(token, Token::RBrace | Token::RParen | Token::RBracket);
        let group = any()
            .filter(open)
            .rewind()
            .ignore_then(custom(move |input| {
                let mut expected = Vec::new();
                loop {
                    match input.peek() {
                        Some(token) if open(&token) => expected.extend(closer(&token)),
                        Some(token) if close(&token) => {
                            if expected.last() != Some(&token) {
                                return Ok(());
                            }
                            expected.pop();
                            if expected.is_empty() {
                                input.skip();
                                return Ok(());
                            }
                        }
                        Some(_) => {}
                        None => return Ok(()),
                    }
                    input.skip();
                }
            }))
            .to(Token::LBrace);
        let tree = choice((
            any().filter(move |token| !open(token) && !close(token)),
            group,
        ));
        let specialization = identifier("specialize")
            .ignore_then(identifier("fn").ignore_then(symbol()).rewind())
            .or_not();
        let body = tree
            .filter(|token| *token != Token::Semicolon)
            .repeated()
            .at_least(1)
            .to_span()
            .then_ignore(just(Token::Semicolon));

        identifier("mod")
            .ignore_then(symbol().or_not())
            .then(
                specialization
                    .then(body)
                    .repeated()
                    .collect::<Vec<_>>()
                    .delimited_by(just(Token::LBrace), just(Token::RBrace)),
            )
            .map(|(name, members)| Self { name, members })
            .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::ModuleText;
    use crate::traits::{parse_regions, source::SourceTokens};

    #[test]
    fn a_closer_of_the_wrong_kind_is_reported_where_it_stands() {
        let input = "mod @m { g digraph ^a { leaf 0; ) ; leaf 1; }; }";
        let source = SourceTokens::new(input);
        let errors =
            parse_regions::<ModuleText<'_>>(&source, input.len(), false, &mut Default::default())
                .unwrap_err();
        assert_eq!(errors[0].span, (32..33).into(), "{errors:?}");
    }

    #[test]
    fn member_spans_keep_nested_delimiters_strings_and_comments() {
        let input = r#"mod @m {
            first "a; } b" [1, (2, 3)] { nested; }; // ignored ; }
            second;
        }"#;
        let source = SourceTokens::new(input);
        let ast =
            parse_regions::<ModuleText<'_>>(&source, input.len(), false, &mut Default::default())
                .unwrap();
        let members: Vec<_> = ast
            .members
            .iter()
            .map(|(_, span)| &input[span.start..span.end])
            .collect();
        assert_eq!(
            members,
            [r#"first "a; } b" [1, (2, 3)] { nested; }"#, "second"]
        );
    }
}
