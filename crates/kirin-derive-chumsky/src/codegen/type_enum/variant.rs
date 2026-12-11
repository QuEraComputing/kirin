//! Detection of type enums and the per-variant layout of their formats.

use kirin_derive_toolkit::ir::fields::FieldCategory;
use kirin_derive_toolkit::ir::{Data, Input, Layout, Statement};
use kirin_lexer::Token;

use crate::ChumskyStatementAttrs;
use crate::codegen::format_for_statement;
use crate::codegen::helpers::HasGlobalFormat;
use crate::format::{Format, FormatElement, FormatOption};
use crate::input::declares_ir_type;

/// One element of a type enum variant's format.
#[derive(Debug, Clone)]
pub(super) enum Piece<'src> {
    /// Literal tokens, with `{{`, `}}`, `[[` and `]]` already mapped to the
    /// delimiters the input lexer produces for them.
    Literal(Vec<Token<'src>>),
    /// An interpolated field, by its position in [`VariantFormat::fields`].
    Field(usize),
}

/// A field of a type enum variant.
#[derive(Debug, Clone)]
pub(super) struct VariantField {
    /// The field name, or `None` for a tuple field.
    pub ident: Option<syn::Ident>,
    /// The field's Rust type.
    pub ty: syn::Type,
    /// The identifier the field is bound to in generated code.
    pub binding: syn::Ident,
}

/// The format of one type enum variant, split into literals and fields.
#[derive(Debug, Clone)]
pub(super) struct VariantFormat<'src> {
    pub name: syn::Ident,
    pub pieces: Vec<Piece<'src>>,
    /// The variant's fields in declaration order.
    pub fields: Vec<VariantField>,
}

impl<'src> VariantFormat<'src> {
    /// Splits a variant's format into pieces.
    ///
    /// Returns `None` unless the variant qualifies for a type enum: it has no
    /// `#[wraps]`, every field is a plain value without a default, and its
    /// format consists only of literal tokens and `{field}` interpolations
    /// that use each field exactly once.
    pub fn of<L: Layout>(stmt: &Statement<L>, format: &'src str) -> Option<Self> {
        if stmt.wraps.is_some() {
            return None;
        }

        let mut collected = stmt.collect_fields();
        collected.sort_by_key(|field| field.index);
        let mut fields = Vec::with_capacity(collected.len());
        for field in &collected {
            if field.category() != FieldCategory::Value || field.has_default() {
                return None;
            }
            fields.push(VariantField {
                ident: field.ident.clone(),
                ty: field.value_type()?.clone(),
                binding: quote::format_ident!("__field{}", field.index),
            });
        }

        let parsed = Format::parse(format, None).ok()?;
        let mut uses = vec![0usize; fields.len()];
        let mut pieces = Vec::new();
        for element in parsed.elements() {
            match element {
                FormatElement::Token(tokens) => {
                    pieces.push(Piece::Literal(tokens.iter().map(unescape).collect()));
                }
                FormatElement::Field(name, FormatOption::Default) => {
                    let position = collected.iter().position(|field| {
                        field.index.to_string() == *name
                            || field.ident.as_ref().is_some_and(|ident| ident == name)
                    })?;
                    uses[position] += 1;
                    pieces.push(Piece::Field(position));
                }
                _ => return None,
            }
        }

        if pieces.is_empty() || uses.iter().any(|&count| count != 1) {
            return None;
        }

        Some(Self {
            name: stmt.name.clone(),
            pieces,
            fields,
        })
    }

    /// Returns an error if a literal holds text the lexer can't read, such as
    /// `~`, which no input could match.
    pub fn check_tokens(&self) -> syn::Result<()> {
        let unreadable = self.pieces.iter().any(|piece| {
            matches!(piece, Piece::Literal(tokens) if tokens.iter().any(|token| matches!(token, Token::Error)))
        });
        if unreadable {
            return Err(syn::Error::new(
                self.name.span(),
                format!(
                    "the format of `{}` contains text the lexer can't read",
                    self.name
                ),
            ));
        }
        Ok(())
    }

    /// Returns whether the variant has no fields.
    pub fn is_unit(&self) -> bool {
        self.fields.is_empty()
    }

    /// Returns whether the variant has named fields.
    pub fn is_named(&self) -> bool {
        self.fields.iter().any(|field| field.ident.is_some())
    }

    /// Returns the identifier a unit variant's format consists of, if it is a
    /// single identifier token.
    pub fn single_identifier(&self) -> Option<&'src str> {
        match self.pieces.as_slice() {
            [Piece::Literal(tokens)] if self.is_unit() => match tokens.as_slice() {
                [Token::Identifier(name)] => Some(name),
                _ => None,
            },
            _ => None,
        }
    }

    /// Returns a pattern or constructor expression for the variant, with each
    /// field bound to its [`VariantField::binding`].
    pub fn constructor(&self, enum_name: &syn::Ident) -> proc_macro2::TokenStream {
        let name = &self.name;
        let bindings = self.fields.iter().map(|field| &field.binding);
        if self.is_unit() {
            quote::quote! { #enum_name::#name }
        } else if self.is_named() {
            let idents = self.fields.iter().map(|field| &field.ident);
            quote::quote! { #enum_name::#name { #(#idents: #bindings),* } }
        } else {
            quote::quote! { #enum_name::#name(#(#bindings),*) }
        }
    }
}

/// Maps a format-string escape to the token the input lexer produces for it.
fn unescape<'src>(token: &Token<'src>) -> Token<'src> {
    match token {
        Token::EscapedLBrace => Token::LBrace,
        Token::EscapedRBrace => Token::RBrace,
        Token::EscapedLBracket => Token::LBracket,
        Token::EscapedRBracket => Token::RBracket,
        other => other.clone(),
    }
}

/// Returns the format strings of a type enum's variants, in declaration order.
///
/// A variant without a format that holds exactly one unnamed field, such as
/// `Number(i64)`, defaults to `"{0}"`.
///
/// Returns `None` if the input is not an enum or another variant has no
/// format.
pub(super) fn variant_formats<L>(ir_input: &Input<L>) -> Option<Vec<String>>
where
    L: Layout<ExtraStatementAttrs = ChumskyStatementAttrs>,
    L::ExtraGlobalAttrs: HasGlobalFormat,
{
    let Data::Enum(data) = &ir_input.data else {
        return None;
    };
    data.variants
        .iter()
        .map(|variant| {
            format_for_statement(ir_input, variant).or_else(|| {
                let fields = variant.collect_fields();
                let newtype = variant.wraps.is_none()
                    && matches!(fields.as_slice(), [field] if field.ident.is_none());
                newtype.then(|| "{0}".to_owned())
            })
        })
        .collect()
}

/// Splits every variant's format into pieces.
///
/// # Panics
///
/// Panics if [`is_type_enum`] does not hold for the input.
pub(super) fn split_variants<'src, L: Layout>(
    ir_input: &Input<L>,
    formats: &'src [String],
) -> Vec<VariantFormat<'src>> {
    let Data::Enum(data) = &ir_input.data else {
        unreachable!("is_type_enum verified this is an enum");
    };
    data.variants
        .iter()
        .zip(formats)
        .map(|(variant, format)| {
            VariantFormat::of(variant, format).expect("is_type_enum verified every variant")
        })
        .collect()
}

/// Checks whether the given input represents a type enum.
///
/// A type enum is an enum without `#[kirin(type = ...)]`, which marks a
/// dialect or language, with at least one variant where every variant:
/// - has no `#[wraps]`,
/// - has only plain value fields (no SSA values, results, blocks, bodies,
///   successors, signatures or symbols) and no field with a default,
/// - has a `#[chumsky(format = "...")]` made of literal tokens and `{field}`
///   interpolations only, which uses every field exactly once; a variant with
///   exactly one unnamed field may leave it out, and defaults to `"{0}"`.
pub fn is_type_enum<L>(ir_input: &Input<L>) -> bool
where
    L: Layout<ExtraStatementAttrs = ChumskyStatementAttrs>,
    L::ExtraGlobalAttrs: HasGlobalFormat,
{
    let Data::Enum(data) = &ir_input.data else {
        return false;
    };
    if declares_ir_type(ir_input) {
        return false;
    }
    let Some(formats) = variant_formats(ir_input) else {
        return false;
    };
    !data.variants.is_empty()
        && data
            .variants
            .iter()
            .zip(&formats)
            .all(|(variant, format)| VariantFormat::of(variant, format).is_some())
}
