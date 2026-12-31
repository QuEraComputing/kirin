//! What a value may not contain, and its input lifetime.
use crate::{
    ChumskyLayout,
    attribute::Attribute,
    attrs::ChumskyFieldAttrs,
    codegen::{
        Syntax,
        value_recursion::{can_be_empty, leading_self_reference},
    },
};
use kirin_derive_toolkit::ir::{
    Data, Input, KirinFieldOptions,
    fields::{Collection, FieldCategory, FieldData},
};
use kirin_derive_toolkit::prelude::darling::FromField;
use proc_macro2::{Ident, TokenStream, TokenTree};
use quote::ToTokens;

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

/// `#[kirin(...)]` and `#[wraps]` configure IR statements, which a value is
/// not. The one exception is `#[kirin(default)]` / `#[kirin(default = expr)]`
/// on a field, which fills a field the format does not mention.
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
    let field_attrs = fields.iter().flat_map(|field| &field.attrs);
    let field_errors = field_attrs
        .filter(|attr| attr.path().is_ident("kirin") && !is_field_default(attr))
        .map(|attr| {
            syn::Error::new_spanned(
                attr,
                "a `#[chumsky(value)]` field takes only `#[kirin(default)]` or \
                 `#[kirin(default = expr)]`; other `#[kirin(...)]` options configure IR statements",
            )
        });
    let item_errors = attrs.into_iter().filter_map(|attr| {
        let message = if attr.path().is_ident("kirin") {
            "`#[kirin(...)]` configures IR statements; a `#[chumsky(value)]` type is a plain value \
             and takes no IR options"
        } else if attr.path().is_ident("wraps") {
            "`#[wraps]` delegates to a dialect; a `#[chumsky(value)]` type parses its own format"
        } else {
            return None;
        };
        Some(syn::Error::new_spanned(attr, message))
    });
    let wraps_on_fields = fields
        .iter()
        .flat_map(|field| &field.attrs)
        .filter(|attr| attr.path().is_ident("wraps"))
        .map(|attr| {
            syn::Error::new_spanned(
                attr,
                "`#[wraps]` delegates to a dialect; a `#[chumsky(value)]` type parses its own format",
            )
        });
    combine(item_errors.chain(wraps_on_fields).chain(field_errors))
}

/// Whether `attr` is `#[kirin(default)]` or `#[kirin(default = expr)]`.
fn is_field_default(attr: &syn::Attribute) -> bool {
    attr.parse_nested_meta(|meta| {
        if !meta.path.is_ident("default") {
            return Err(meta.error("not `default`"));
        }
        if meta.input.peek(syn::Token![=]) {
            meta.value()?.parse::<syn::Expr>()?;
        }
        Ok(())
    })
    .is_ok()
}

/// A value holds parsed values only, so every field is a plain value.
///
/// The shared input classifies fields by the last segment of their type's
/// path, which would mistake a user value named `Signature` or `Symbol` for
/// an IR handle. An actual IR handle has no `HasParser<Output = Self>`, so
/// the field parser bound on the impl rejects it.
pub(super) fn fields_as_values(
    ast: &syn::DeriveInput,
    input: &mut Input<ChumskyLayout>,
) -> syn::Result<()> {
    let items = match &mut input.data {
        Data::Struct(data) => std::slice::from_mut(&mut data.0),
        Data::Enum(data) => data.variants.as_mut_slice(),
    };
    for stmt in items {
        let fields = match &ast.data {
            syn::Data::Struct(data) => &data.fields,
            syn::Data::Enum(data) => {
                let variant = data.variants.iter().find(|v| v.ident == stmt.name);
                &variant.expect("statement comes from a variant").fields
            }
            syn::Data::Union(_) => unreachable!("rejected with the attributes"),
        };
        for field in &mut stmt.fields {
            if field.category() == FieldCategory::Value {
                continue;
            }
            let syn_field = fields.iter().nth(field.index).expect("field index");
            let options = KirinFieldOptions::from_field(syn_field)?;
            field.collection = Collection::Single;
            field.data = FieldData::Value {
                ty: syn_field.ty.clone(),
                default: options.default,
                into: false,
                extra: ChumskyFieldAttrs::from_field(syn_field)?,
            };
        }
    }
    Ok(())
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

pub(super) fn check_left_recursion(
    input: &Input<ChumskyLayout>,
    syntax: &Syntax<'_>,
) -> syn::Result<()> {
    let statements = match &input.data {
        Data::Struct(data) => std::slice::from_ref(&data.0),
        Data::Enum(data) => data.variants.as_slice(),
    };
    for stmt in statements {
        let Some(statement) = syntax.statements.get(&stmt.name) else {
            continue;
        };
        if statement.recursive.is_empty() {
            continue;
        }
        let Some(format) = &statement.format else {
            continue;
        };
        let names = crate::visitor::build_field_map(stmt, &statement.fields);
        let attribute = |name: &str| names.get(name).and_then(|field| Attribute::of(field));
        let can_be_empty = |name: &str| {
            attribute(name).is_some_and(|attribute| can_be_empty(attribute.ty, attribute.with))
        };
        for attribute in format
            .leading_fields(can_be_empty)
            .into_iter()
            .filter_map(attribute)
            // StrictList starts with its element parser. Other adapters may consume a prefix.
            .filter(|attribute| attribute.uses_element_parser())
        {
            if let Some(span) = leading_self_reference(&input.name, attribute.ty) {
                return Err(syn::Error::new(
                    span,
                    "a value cannot start with a value of its own type. Put a token \
                     before this field",
                ));
            }
        }
    }
    Ok(())
}
