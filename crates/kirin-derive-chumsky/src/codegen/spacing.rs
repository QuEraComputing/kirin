//! Token spacing shared by the generated pretty printers.
//!
//! The statement printer and the type enum `Display` impl both turn the
//! literal tokens of a format string into text with these rules, so a literal
//! is spaced the same way wherever it is printed.
//!
//! Angle brackets (`<` / `>`) follow the same tight spacing as parentheses and
//! brackets: no space after `<` and none before `>`. No statement format in
//! the workspace uses them today; type enums need `<1, 2>` rather than
//! `< 1, 2 >`.

use kirin_lexer::Token;

/// Renders literal format tokens as text.
///
/// Tokens are separated by single spaces, except that `<` stays tight with the
/// following token and `>` stays tight with the preceding one (like `(` / `)`).
/// A leading space is added when the literal follows a field-like element,
/// unless it starts with a comma or a closing delimiter; a trailing space is
/// added when it precedes one, unless it ends with an opening delimiter.
pub(crate) fn tokens_to_string_with_spacing(
    tokens: &[Token],
    add_leading_space: bool,
    add_trailing_space: bool,
) -> String {
    let mut result = String::new();

    if add_leading_space && !tokens.is_empty() {
        let needs_leading_space = !matches!(
            tokens.first(),
            Some(Token::Comma)
                | Some(Token::RBrace)
                | Some(Token::RParen)
                | Some(Token::RBracket)
                | Some(Token::RAngle)
        );
        if needs_leading_space {
            result.push(' ');
        }
    }

    for (i, token) in tokens.iter().enumerate() {
        if i > 0 {
            let prev = &tokens[i - 1];
            let tight = matches!(prev, Token::LAngle) || matches!(token, Token::RAngle);
            if !tight {
                result.push(' ');
            }
        }
        match token {
            Token::EscapedLBrace => result.push('{'),
            Token::EscapedRBrace => result.push('}'),
            Token::EscapedLBracket => result.push('['),
            Token::EscapedRBracket => result.push(']'),
            other => result.push_str(&other.to_string()),
        }
    }

    if add_trailing_space && tokens_need_trailing_space(tokens) {
        result.push(' ');
    }

    result
}

/// Returns whether a field-like element after these tokens needs a space.
pub(crate) fn tokens_need_trailing_space(tokens: &[Token]) -> bool {
    tokens.last().is_some_and(|token| {
        !matches!(
            token,
            Token::LBrace | Token::LParen | Token::LBracket | Token::LAngle
        )
    })
}
