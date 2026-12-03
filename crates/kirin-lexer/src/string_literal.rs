use std::borrow::Cow;

use crate::{Logos, Token};

/// Formats a string as a quoted Kirin literal using Rust's string debug escapes.
pub fn escape_string_literal(value: &str) -> String {
    format!("{value:?}")
}

/// Decodes a double-quoted string with Rust escapes, such as the text in [crate::Token::StringLit].
///
/// Returns [None] for malformed literals or invalid Unicode scalars.
pub fn unescape_string_literal(literal: &str) -> Option<String> {
    let literal = if literal.contains('\r') {
        // Kirin accepts literal carriage returns. Check the token before
        // escaping them so an invalid backslash followed by CR stays invalid.
        if !matches!(Token::lexer(literal).next(), Some(Ok(Token::StringLit(quoted))) if quoted == literal)
        {
            return None;
        }
        Cow::Owned(literal.replace('\r', r"\r"))
    } else {
        Cow::Borrowed(literal)
    };
    let parsed = litrs::StringLit::parse(literal.as_ref()).ok()?;
    if parsed.is_raw_string() || !parsed.suffix().is_empty() {
        return None;
    }
    Some(parsed.into_value().into_owned())
}

#[cfg(test)]
mod tests {
    use super::unescape_string_literal;

    #[test]
    fn rejects_unsupported_literal_spellings() {
        for input in [
            r#""\b""#,
            r#""\f""#,
            r#"r"text""#,
            r#""text"suffix"#,
            "\"\\\r\"",
        ] {
            assert_eq!(unescape_string_literal(input), None, "{input:?}");
        }
    }
}
