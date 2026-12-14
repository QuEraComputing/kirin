use kirin_ir::Dialect;

use super::{BoxedParser, EmitContext, EmitError, HasParser, ParserError, TokenInput};
use chumsky::prelude::*;

/// Parses the contents of a dialect attribute field.
///
/// By default the field's Rust type supplies the parser. A dialect can select
/// a different implementation with `#[chumsky(with = Adapter)]`. Delimiters
/// and other surrounding tokens belong to the statement format.
/// Explicit adapters and built-in list, array, and optional field adapters use
/// [`EmitIR`](super::EmitIR) to convert the parsed value into the stored attribute.
pub trait ParseField<'t, T> {
    type Parsed: Clone + PartialEq;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed>;
}

/// Parses a default field that can appear outside an optional section.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be used as a required attribute field",
    note = "put optional fields and their surrounding punctuation inside an optional `[...]` section"
)]
pub trait RequiredField<'t, T>: ParseField<'t, T> {
    fn parse_required_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        Self::parse_field()
    }
}

/// Emits a default concrete field. Implementations select conversion by Rust
/// type, including through aliases. Identity-parsed scalar attributes can
/// retain their existing clone-based conversion.
#[doc(hidden)]
pub trait EmitDefaultField<'t, Parsed, L: Dialect>: Sized {
    fn emit_default_field(parsed: &Parsed, ctx: &mut EmitContext<'_, L>)
    -> Result<Self, EmitError>;
}

/// Supplies the parsed field value when the enclosing optional section is absent.
pub trait OptionalField<'t, T>: ParseField<'t, T> {
    fn absent() -> Self::Parsed;
}

/// Parser combinators shared by the built-in and downstream field adapters.
pub struct FieldParser;

impl FieldParser {
    /// A trailing section starting with a literal cannot match at EOF.
    /// Avoid a speculative error there. For nonempty input, preserve the
    /// normal backtracking and diagnostics of the entire optional section.
    #[doc(hidden)]
    pub fn optional_tail<'t, I: TokenInput<'t>, O>(
        parser: impl Parser<'t, I, O, ParserError<'t>>,
    ) -> impl Parser<'t, I, Option<O>, ParserError<'t>> {
        let optional = parser.or_not();
        custom::<_, I, _, ParserError<'t>>(move |input| {
            if input.peek().is_none() {
                Ok(None)
            } else {
                input.parse(&optional)
            }
        })
    }

    /// Parse an ordered, comma-separated list, accepting a trailing comma.
    pub fn list<'t, I: TokenInput<'t>, T: 't>(
        item: BoxedParser<'t, I, T>,
    ) -> BoxedParser<'t, I, Vec<T>> {
        item.separated_by(just(kirin_lexer::Token::Comma))
            .allow_trailing()
            .collect::<Vec<_>>()
            .boxed()
    }
}

impl<'t, T: super::HasParser<'t>> ParseField<'t, T> for T {
    type Parsed = T::Output;

    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self::Parsed> {
        <T as super::HasParser<'t>>::parser()
    }
}

impl<'t, T: HasParser<'t>> RequiredField<'t, T> for T {}

impl<'t, T, L> EmitDefaultField<'t, T, L> for T
where
    T: HasParser<'t, Output = T> + Clone,
    L: Dialect,
{
    fn emit_default_field(parsed: &T, _: &mut EmitContext<'_, L>) -> Result<Self, EmitError> {
        Ok(parsed.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kirin_lexer::Token;

    #[test]
    fn skips_empty_tail_but_keeps_incomplete_suffix_diagnostics() {
        let tokens = [Token::Arrow, Token::Int("1")];
        let arrow = custom::<_, &[Token], _, ParserError>(|input| {
            assert!(input.peek().is_some(), "attempted a token after EOF");
            input.parse(just(Token::Arrow))
        });
        let tail = FieldParser::optional_tail(arrow.ignore_then(just(Token::Int("1"))));
        assert_eq!(tail.parse(&[]).unwrap(), None);
        assert_eq!(tail.parse(&tokens).unwrap(), Some(Token::Int("1")));
        let errors = tail.parse(&tokens[..1]).into_errors();
        assert_eq!(errors[0].span().into_range(), 1..1);
    }
}
