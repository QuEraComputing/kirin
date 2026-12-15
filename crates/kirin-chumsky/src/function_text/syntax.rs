use chumsky::input::Stream;
use chumsky::prelude::*;
use kirin_ir::{Dialect, Signature};
use kirin_lexer::{Token, lex_source};

use crate::ast::SymbolName;
use crate::parsers::{identifier, return_clause, symbol};
use crate::traits::{HasParser, ParserError, TokenInput};

pub(super) type RichError<'src> = Rich<'src, Token<'src>, SimpleSpan>;

#[derive(Debug, Clone)]
pub(super) struct Header<'src, T> {
    #[allow(dead_code)]
    pub stage: SymbolName<'src>,
    #[allow(dead_code)]
    pub function: SymbolName<'src>,
    pub signature: Signature<T>,
    pub span: SimpleSpan,
}

#[derive(Debug, Clone)]
pub(super) enum Declaration<'src, T> {
    Stage(Header<'src, T>),
    Specialize {
        stage: SymbolName<'src>,
        /// Span of the definition (from keyword through closing `}`).
        definition_span: SimpleSpan,
        /// Span of the entire specialize declaration.
        span: SimpleSpan,
    },
}

#[derive(Debug, Clone)]
struct ParsedFnSignature<'src, T> {
    function: SymbolName<'src>,
    signature: Signature<T>,
}

fn type_list_parser<'src, I, L>() -> impl Parser<'src, I, Vec<L::Type>, ParserError<'src>>
where
    I: TokenInput<'src>,
    L: Dialect + HasParser<'src>,
    L::Type: HasParser<'src, Output = L::Type>,
{
    L::Type::parser()
        .separated_by(just(Token::Comma))
        .collect::<Vec<_>>()
        .delimited_by(just(Token::LParen), just(Token::RParen))
        .labelled("type list")
}

fn fn_signature_parser<'src, I, L>()
-> impl Parser<'src, I, ParsedFnSignature<'src, L::Type>, ParserError<'src>>
where
    I: TokenInput<'src>,
    L: Dialect + HasParser<'src>,
    L::Type: HasParser<'src, Output = L::Type>,
{
    identifier("fn")
        .ignore_then(symbol())
        .then(type_list_parser::<I, L>())
        .then(return_clause(L::Type::parser()))
        .map(|((function, params), rets)| ParsedFnSignature {
            function,
            signature: Signature::new().takes(params).returns_each(rets),
        })
        .labelled("function signature")
}

/// Scan the body after the parsed signature. Legacy tagged bodies and custom
/// projected formats can have a header before their opening brace. Skip braces
/// within a parenthesized header and stop at the next declaration if the body
/// is missing.
fn definition_body<'src, I>() -> impl Parser<'src, I, (), ParserError<'src>>
where
    I: TokenInput<'src>,
{
    chumsky::primitive::custom(|input: &mut chumsky::input::InputRef<'src, '_, I, _>| {
        let mut parentheses = 0;
        loop {
            let start = input.cursor();
            match input.next() {
                Some(Token::LBrace) if parentheses == 0 => break,
                Some(Token::LParen) => parentheses += 1,
                Some(Token::RParen) if parentheses > 0 => parentheses -= 1,
                Some(Token::Identifier("stage" | "specialize"))
                    if parentheses == 0 && matches!(input.peek(), Some(Token::Symbol(_))) =>
                {
                    return Err(Rich::custom(
                        input.span_since(&start),
                        "expected '{' in function definition",
                    ));
                }
                Some(Token::Semicolon | Token::RBrace) if parentheses == 0 => {
                    return Err(Rich::custom(
                        input.span_since(&start),
                        "expected '{' in function definition",
                    ));
                }
                Some(_) => {}
                None => {
                    return Err(Rich::custom(
                        input.span_since(&start),
                        "expected '{' in function definition",
                    ));
                }
            }
        }
        let start = input.cursor();
        let mut depth = 1;
        while depth > 0 {
            match input.next() {
                Some(Token::LBrace) => depth += 1,
                Some(Token::RBrace) => depth -= 1,
                Some(_) => {}
                None => {
                    return Err(Rich::custom(input.span_since(&start), "unclosed '{'"));
                }
            }
        }
        Ok(())
    })
}

fn declaration_parser<'src, I, L>()
-> impl Parser<'src, I, Declaration<'src, L::Type>, ParserError<'src>>
where
    I: TokenInput<'src>,
    L: Dialect + HasParser<'src>,
    L::Type: HasParser<'src, Output = L::Type>,
{
    let stage_decl = identifier("stage")
        .ignore_then(symbol())
        .then(fn_signature_parser::<I, L>())
        .then_ignore(just(Token::Semicolon))
        .map_with(|(stage, sig), extra| {
            Declaration::Stage(Header {
                stage,
                function: sig.function,
                signature: sig.signature,
                span: extra.span(),
            })
        });

    // Parse the signature to locate the body, then pass the entire definition
    // to the dialect's statement parser for its format and body validation.
    let specialize_decl = identifier("specialize")
        .ignore_then(symbol())
        .then(
            fn_signature_parser::<I, L>()
                .ignore_then(definition_body::<I>())
                .to_span(),
        )
        .map_with(|(stage, definition_span), extra| Declaration::Specialize {
            stage,
            definition_span,
            span: extra.span(),
        });

    choice((stage_decl, specialize_decl))
}

pub(super) fn tokenize<'src>(src: &'src str) -> Vec<(Token<'src>, SimpleSpan)> {
    lex_source(src)
        .map(|(token, span)| (token, SimpleSpan::from(span)))
        .collect()
}

/// Parse the declaration that starts `tokens`.
///
/// A parse reads its whole input, so parsing every declaration against the
/// rest of the program would cost time quadratic in the number of
/// declarations. A declaration ends before the next `stage @..` or
/// `specialize @..`, so the tokens up to there are parsed first. A parse
/// that succeeds on them never looked past them: a declaration cut short
/// lacks its `;` or closing `}`. Otherwise, as when a body itself holds such
/// a keyword, the rest of the program is parsed, which reports the errors.
pub(super) fn parse_one_declaration<'src, L>(
    tokens: &[(Token<'src>, SimpleSpan)],
) -> Result<(Declaration<'src, L::Type>, SimpleSpan), Vec<RichError<'src>>>
where
    L: Dialect + HasParser<'src>,
    L::Type: HasParser<'src, Output = L::Type>,
{
    let next = tokens
        .windows(2)
        .skip(1)
        .position(|pair| {
            matches!(
                pair,
                [
                    (Token::Identifier("stage" | "specialize"), _),
                    (Token::Symbol(_), _)
                ]
            )
        })
        .map_or(tokens.len(), |index| index + 1);
    match next < tokens.len() {
        true => parse_declaration_tokens::<L>(&tokens[..next])
            .or_else(|_| parse_declaration_tokens::<L>(tokens)),
        false => parse_declaration_tokens::<L>(tokens),
    }
}

pub(super) fn parse_declaration_tokens<'src, L>(
    tokens: &[(Token<'src>, SimpleSpan)],
) -> Result<(Declaration<'src, L::Type>, SimpleSpan), Vec<RichError<'src>>>
where
    L: Dialect + HasParser<'src>,
    L::Type: HasParser<'src, Output = L::Type>,
{
    let end = tokens.last().map(|(_, span)| span.end).unwrap_or_default();
    let eoi = SimpleSpan::from(end..end);
    let stream = Stream::from_iter(tokens.to_vec()).map(eoi, |(token, span)| (token, span));

    declaration_parser::<_, L>()
        .map_with(|declaration, extra| (declaration, extra.span()))
        .then_ignore(any().repeated())
        .parse(stream)
        .into_result()
}
