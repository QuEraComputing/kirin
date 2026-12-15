//! What a value may not contain, and its input lifetime.
use crate::ChumskyLayout;
use kirin_derive_toolkit::ir::{Data, Input, fields::FieldCategory};
use proc_macro2::{Ident, TokenStream, TokenTree};
use quote::ToTokens;
use syn::spanned::Spanned;

/// Rename the type's lifetime to `'t`, the input lifetime the generated
/// parser code is written against. Renaming is invisible outside the derive.
pub(super) fn rename_input_lifetime(ast: syn::DeriveInput) -> syn::Result<syn::DeriveInput> {
    let lifetimes: Vec<_> = ast.generics.lifetimes().map(|lt| &lt.lifetime).collect();
    let from = match lifetimes.as_slice() {
        [] => return Ok(ast),
        _ if lifetimes.iter().any(|lt| lt.ident == "t") => return Ok(ast),
        [only] => only.ident.clone(),
        [_, second, ..] => {
            return Err(syn::Error::new(
                second.span(),
                "a `#[chumsky(value)]` type with several lifetimes must name the one borrowing \
                 the parsed source `'t`",
            ));
        }
    };
    let tokens = ast.to_token_stream();
    if mentions_lifetime(tokens.clone(), "t") {
        return Err(syn::Error::new(
            from.span(),
            "rename the lifetime `'t` used inside this type: the input lifetime is renamed to `'t`",
        ));
    }
    syn::parse2(rename_lifetime(tokens, &from))
}

fn mentions_lifetime(tokens: TokenStream, name: &str) -> bool {
    let mut quote = false;
    tokens.into_iter().any(|token| {
        let found = match &token {
            TokenTree::Ident(ident) => quote && ident == name,
            TokenTree::Group(group) => mentions_lifetime(group.stream(), name),
            TokenTree::Punct(_) | TokenTree::Literal(_) => false,
        };
        quote = matches!(&token, TokenTree::Punct(p) if p.as_char() == '\'');
        found
    })
}

fn rename_lifetime(tokens: TokenStream, from: &Ident) -> TokenStream {
    let mut quote = false;
    tokens
        .into_iter()
        .map(|token| {
            let renamed = match token {
                TokenTree::Ident(ident) if quote && ident == *from => {
                    TokenTree::Ident(Ident::new("t", ident.span()))
                }
                TokenTree::Group(group) => {
                    let mut renamed = proc_macro2::Group::new(
                        group.delimiter(),
                        rename_lifetime(group.stream(), from),
                    );
                    renamed.set_span(group.span());
                    TokenTree::Group(renamed)
                }
                token => token,
            };
            quote = matches!(&renamed, TokenTree::Punct(p) if p.as_char() == '\'');
            renamed
        })
        .collect()
}

/// `#[kirin(...)]` and `#[wraps]` configure IR statements, which a value is not.
pub(super) fn reject_ir_attributes(ast: &syn::DeriveInput) -> syn::Result<()> {
    let mut attrs: Vec<&syn::Attribute> = ast.attrs.iter().collect();
    let fields: Vec<&syn::Field> = match &ast.data {
        syn::Data::Struct(data) => data.fields.iter().collect(),
        syn::Data::Enum(data) => {
            attrs.extend(data.variants.iter().flat_map(|variant| &variant.attrs));
            data.variants.iter().flat_map(|v| &v.fields).collect()
        }
        syn::Data::Union(data) => {
            return Err(syn::Error::new(
                data.union_token.span,
                "`#[chumsky(value)]` supports structs and enums",
            ));
        }
    };
    attrs.extend(fields.iter().flat_map(|field| &field.attrs));
    combine(attrs.into_iter().filter_map(|attr| {
        let message = if attr.path().is_ident("kirin") {
            "`#[kirin(...)]` configures IR statements; a `#[chumsky(value)]` type is a plain value \
             and takes no IR options"
        } else if attr.path().is_ident("wraps") {
            "`#[wraps]` delegates to a dialect; a `#[chumsky(value)]` type parses its own format"
        } else {
            return None;
        };
        Some(syn::Error::new_spanned(attr, message))
    }))
}

/// A value holds parsed values only, never IR handles or bodies.
pub(super) fn reject_ir_fields(
    ast: &syn::DeriveInput,
    input: &Input<ChumskyLayout>,
) -> syn::Result<()> {
    let items = match &input.data {
        Data::Struct(data) => std::slice::from_ref(&data.0),
        Data::Enum(data) => data.variants.as_slice(),
    };
    let mut errors = Vec::new();
    for stmt in items {
        let fields = match &ast.data {
            syn::Data::Struct(data) => &data.fields,
            syn::Data::Enum(data) => {
                let variant = data.variants.iter().find(|v| v.ident == stmt.name);
                &variant.expect("statement comes from a variant").fields
            }
            syn::Data::Union(_) => unreachable!("rejected with the attributes"),
        };
        for field in &stmt.fields {
            let advice = match field.category() {
                FieldCategory::Value => continue,
                FieldCategory::Argument | FieldCategory::Result => {
                    "is an IR SSA value; use `NameofSSAValue<'t>` for an SSA name"
                }
                FieldCategory::Symbol => "is an IR symbol; use `SymbolName<'t>` for a symbol name",
                FieldCategory::Block | FieldCategory::Successor => "is an IR block reference",
                FieldCategory::Signature => "is an IR signature",
                FieldCategory::CFG | FieldCategory::DiGraph | FieldCategory::UnGraph => {
                    "is an IR body"
                }
            };
            let syn_field = fields.iter().nth(field.index).expect("field index");
            let name = syn_field
                .ident
                .as_ref()
                .map_or_else(|| field.index.to_string(), ToString::to_string);
            let ty = &syn_field.ty;
            errors.push(syn::Error::new_spanned(
                syn_field,
                format!(
                    "`{name}: {}` {advice}; a `#[chumsky(value)]` type holds parsed values only",
                    ty.to_token_stream()
                ),
            ));
        }
    }
    combine(errors)
}

/// Report every error at once.
fn combine(errors: impl IntoIterator<Item = syn::Error>) -> syn::Result<()> {
    let mut errors = errors.into_iter();
    errors.next().map_or(Ok(()), |first| {
        Err(errors.fold(first, |mut all, err| {
            all.combine(err);
            all
        }))
    })
}
