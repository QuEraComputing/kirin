//! Format rules for bodies. A body's statements are captured by counting
//! braces and parsed later, so every body projection sits directly inside
//! `{{ .. }}`, and an ordered body ends with a literal tail before its yields.
use kirin_lexer::Token;

use crate::format::{BodyProjection, Format, FormatElement, FormatOption};

fn opens(element: Option<&FormatElement<'_>>) -> bool {
    matches!(element, Some(FormatElement::Token { tokens, .. }) if tokens.last() == Some(&Token::EscapedLBrace))
}

fn closes(element: Option<&FormatElement<'_>>) -> bool {
    matches!(element, Some(FormatElement::Token { tokens, .. }) if tokens.first() == Some(&Token::EscapedRBrace))
}

fn is_body(element: &FormatElement<'_>) -> bool {
    matches!(
        element,
        FormatElement::Field(
            _,
            FormatOption::Body(
                BodyProjection::Body | BodyProjection::Statements | BodyProjection::Yields
            )
        )
    )
}

/// Whether every `{{` opens a body projection and every `}}` closes one.
/// The parse driver folds brace groups on the assumption that they are
/// bodies, so a literal brace around anything else would make it fall back
/// to the slow exact parse, or, if a body could take the same group, choose
/// differently from it.
fn braces_delimit_bodies(elements: &[FormatElement<'_>]) -> bool {
    let projection = |element: Option<&FormatElement<'_>>, allowed: &[BodyProjection]| matches!(element, Some(FormatElement::Field(_, FormatOption::Body(p))) if allowed.contains(p));
    elements
        .iter()
        .enumerate()
        .all(|(index, element)| match element {
            FormatElement::Token { tokens, .. } => {
                tokens.iter().enumerate().all(|(at, token)| match token {
                    Token::EscapedLBrace => {
                        at + 1 == tokens.len()
                            && projection(
                                elements.get(index + 1),
                                &[BodyProjection::Body, BodyProjection::Statements],
                            )
                    }
                    Token::EscapedRBrace => {
                        at == 0
                            && projection(
                                index.checked_sub(1).and_then(|i| elements.get(i)),
                                &[BodyProjection::Body, BodyProjection::Yields],
                            )
                    }
                    _ => true,
                })
            }
            FormatElement::Optional(inner) => braces_delimit_bodies(inner),
            _ => true,
        })
}

/// The brace depth after `elements`, or `None` if a `}}` closes no `{{` or an
/// optional section is unbalanced on its own.
fn brace_depth(elements: &[FormatElement<'_>]) -> Option<usize> {
    elements
        .iter()
        .try_fold(0usize, |depth, element| match element {
            FormatElement::Token { tokens, .. } => {
                tokens.iter().try_fold(depth, |depth, token| match token {
                    Token::EscapedLBrace => Some(depth + 1),
                    Token::EscapedRBrace => depth.checked_sub(1),
                    _ => Some(depth),
                })
            }
            FormatElement::Optional(inner) => (brace_depth(inner)? == 0).then_some(depth),
            _ => Some(depth),
        })
}

/// Check that the literal braces of a value record pair up.
///
/// A value record has no bodies, but it can be a field of a statement inside
/// one, and a body is captured by counting braces, so a lone brace would
/// leave the enclosing body unclosed. Paired braces are sound there, but the
/// parse driver folds them as if they were a body, so the folded parse fails
/// and the source is parsed again without folding.
pub(crate) fn validate_value_braces(
    format: &Format<'_>,
    span: proc_macro2::Span,
) -> syn::Result<()> {
    if brace_depth(format.elements()) == Some(0) {
        return Ok(());
    }
    Err(syn::Error::new(
        span,
        "a value record's `{{` and `}}` must pair up, and those in an optional section \
         must pair up inside it: the record may be a field of a statement in a body, \
         whose end is found by counting braces",
    ))
}

/// Check that each body projection is braced and each ordered tail literal.
pub(crate) fn validate_regions(format: &Format<'_>, span: proc_macro2::Span) -> syn::Result<()> {
    let error = |message: String| Err(syn::Error::new(span, message));
    let elements = format.elements();
    if !braces_delimit_bodies(elements) {
        return error(
            "`{{` and `}}` only delimit a body: `{{` goes right before `{x:body}` or \
             `{x:statements}`, and `}}` right after `{x:body}` or `{x:yields}`"
                .to_owned(),
        );
    }
    for (index, element) in elements.iter().enumerate() {
        let FormatElement::Field(name, FormatOption::Body(projection)) = element else {
            if let FormatElement::Optional(inner) = element
                && inner.iter().any(is_body)
            {
                return error("a body cannot be inside an optional section".to_owned());
            }
            continue;
        };
        match projection {
            BodyProjection::Body | BodyProjection::Statements
                if !opens(index.checked_sub(1).and_then(|i| elements.get(i))) =>
            {
                let projection = if *projection == BodyProjection::Body {
                    "body"
                } else {
                    "statements"
                };
                return error(format!("`{{{name}:{projection}}}` must follow `{{{{`"));
            }
            BodyProjection::Body if !closes(elements.get(index + 1)) => {
                return error(format!("`{{{name}:body}}` must be followed by `}}}}`"));
            }
            BodyProjection::Statements => {
                let tail = elements[index + 1..]
                    .iter()
                    .position(|element| !matches!(element, FormatElement::Token { .. }))
                    .map_or(elements.len(), |offset| index + 1 + offset);
                // The tail is the only separator between the statements and
                // the yields, so it needs at least one token.
                let nonempty = index + 1 < tail;
                let tokens: Vec<_> = elements[index + 1..tail]
                    .iter()
                    .flat_map(|element| match element {
                        FormatElement::Token { tokens, .. } => tokens.clone(),
                        _ => Vec::new(),
                    })
                    .collect();
                // The exit is split off from the end, past the yields' SSA
                // names and commas, so the tail must hold no SSA name and be
                // more than a comma.
                let separable = !tokens.iter().any(|t| matches!(t, Token::SSAValue(_)))
                    && tokens.as_slice() != [Token::Comma];
                let literal = nonempty && separable && elements[index + 1..tail].iter().all(|element| {
                    matches!(element, FormatElement::Token { tokens, .. }
                        if !tokens.iter().any(|t| matches!(t, Token::EscapedLBrace | Token::EscapedRBrace)))
                });
                let yields = matches!(
                    elements.get(tail),
                    Some(FormatElement::Field(other, FormatOption::Body(BodyProjection::Yields))) if other == name
                );
                if !literal || !yields || !closes(elements.get(tail + 1)) {
                    return error(format!(
                        "an ordered body is `{{{{ {{{name}:statements}} <literal tokens> {{{name}:yields}} }}}}` \
                         with a literal tail that holds no SSA name and is not a lone `,`; \
                         put fields outside the braces"
                    ));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn balanced(text: &str) -> bool {
        let format = Format::parse(text, None).unwrap();
        validate_value_braces(&format, proc_macro2::Span::call_site()).is_ok()
    }

    #[test]
    fn value_braces_must_pair_up() {
        for text in [
            "rec {{ {n} }}",
            "a {{ {{ {n} }} }} b",
            "x[ {{ {n} }}]",
            "{n}",
        ] {
            assert!(balanced(text), "{text}");
        }
        for text in [
            "func {n} {{",
            "{n} }}",
            "}} {n} {{",
            "x[ {{] {n} }}",
            "{{ {n}[ }}]",
        ] {
            assert!(!balanced(text), "{text}");
        }
    }
}
