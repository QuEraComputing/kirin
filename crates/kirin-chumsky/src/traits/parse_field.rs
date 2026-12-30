use kirin_ir::Dialect;

use super::{BoxedParser, EmitContext, EmitError, HasParser, TokenInput};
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
    /// Parse an ordered, comma-separated list, accepting a trailing comma.
    pub fn list<'t, I: TokenInput<'t>, T: 't>(
        item: BoxedParser<'t, I, T>,
    ) -> BoxedParser<'t, I, Vec<T>> {
        item.separated_by(just(kirin_lexer::Token::Comma))
            .allow_trailing()
            .collect::<Vec<_>>()
            .boxed()
    }

    /// Build the parser when it first runs, so that the parser of a recursive
    /// value can contain itself.
    pub fn lazy<'t, I: TokenInput<'t>, T: 't>(
        build: fn() -> BoxedParser<'t, I, T>,
    ) -> BoxedParser<'t, I, T> {
        let parser = std::cell::OnceCell::new();
        custom(move |input| input.parse(parser.get_or_init(build))).boxed()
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
