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
        // from splitting a member. Counting brackets needs no recursion; the
        // member's own parse checks that they pair up. The lexer already
        // handles strings and comments.
        let open =
            |token: &Token<'_>| matches!(token, Token::LBrace | Token::LParen | Token::LBracket);
        let close =
            |token: &Token<'_>| matches!(token, Token::RBrace | Token::RParen | Token::RBracket);
        let group = any()
            .filter(open)
            .ignore_then(custom(move |input| {
                let mut depth = 1usize;
                loop {
                    let start = input.cursor();
                    match input.next() {
                        Some(token) if open(&token) => depth += 1,
                        Some(token) if close(&token) => {
                            depth -= 1;
                            if depth == 0 {
                                return Ok(());
                            }
                        }
                        Some(_) => {}
                        None => {
                            return Err(Rich::custom(
                                input.span_since(&start),
                                "unclosed delimiter",
                            ));
                        }
                    }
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
    use crate::traits::{SourceTokens, parse_regions};

    #[test]
    fn member_spans_keep_nested_delimiters_strings_and_comments() {
        let input = r#"mod @m {
            first "a; } b" [1, (2, 3)] { nested; }; // ignored ; }
            second;
        }"#;
        let source = SourceTokens::new(input);
        let ast = parse_regions::<ModuleText<'_>>(&source, input.len(), false).unwrap();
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
