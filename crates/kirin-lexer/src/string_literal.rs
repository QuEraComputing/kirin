/// Formats a string as a quoted Kirin literal using Rust's string debug escapes.
pub fn escape_string_literal(value: &str) -> String {
    format!("{value:?}")
}

/// Decodes a full quoted Kirin literal, such as the text in [crate::Token::StringLit].
///
/// Returns [None] for malformed literals or invalid Unicode scalars.
/// Legacy `\b` and `\f` spellings retain their backslashes.
pub fn unescape_string_literal(literal: &str) -> Option<String> {
    let contents = literal.strip_prefix('"')?.strip_suffix('"')?;
    let mut decoded = String::with_capacity(contents.len());
    let mut chars = contents.chars();

    while let Some(c) = chars.next() {
        if c == '"' {
            return None;
        }
        if c != '\\' {
            decoded.push(c);
            continue;
        }

        let escaped = match chars.next()? {
            '"' => '"',
            '\\' => '\\',
            '0' => '\0',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            c @ ('b' | 'f') => {
                decoded.push('\\');
                c
            }
            'u' => {
                let digits = chars.as_str().strip_prefix('{')?;
                let (digits, rest) = digits.split_once('}')?;
                if !(1..=6).contains(&digits.len())
                    || !digits.bytes().all(|byte| byte.is_ascii_hexdigit())
                {
                    return None;
                }
                chars = rest.chars();
                char::from_u32(u32::from_str_radix(digits, 16).ok()?)?
            }
            _ => return None,
        };
        decoded.push(escaped);
    }
    Some(decoded)
}
