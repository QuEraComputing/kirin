//! `HasParser` body generation for type enums.

use std::cmp::Reverse;

use proc_macro2::TokenStream;
use quote::quote;

use super::variant::{Piece, VariantFormat};

impl VariantFormat<'_> {
    /// The number of input tokens the variant matches, counting each field as
    /// one.
    fn length(&self) -> usize {
        self.pieces
            .iter()
            .map(|piece| match piece {
                Piece::Literal(tokens) => tokens.len(),
                Piece::Field(_) => 1,
            })
            .sum()
    }

    /// Generates a parser for this variant: each literal token is matched
    /// with `just`, each field with its type's `HasParser` impl.
    fn parser(&self, enum_name: &syn::Ident, crate_path: &syn::Path) -> TokenStream {
        let mut parts: Vec<(TokenStream, TokenStream)> = Vec::new();
        for piece in &self.pieces {
            match piece {
                Piece::Literal(tokens) => {
                    parts.extend(tokens.iter().map(|token| {
                        (quote! { just(#crate_path::#token).ignored() }, quote! { _ })
                    }))
                }
                Piece::Field(position) => {
                    let field = &self.fields[*position];
                    let ty = &field.ty;
                    let binding = &field.binding;
                    parts.push((
                        quote! { <#ty as #crate_path::HasParser<'t>>::parser::<__I>() },
                        quote! { #binding },
                    ));
                }
            }
        }

        let mut parts = parts.into_iter();
        let (mut chain, mut pattern) = parts.next().expect("a type enum format is not empty");
        for (parser, binding) in parts {
            chain = quote! { #chain.then(#parser) };
            pattern = quote! { (#pattern, #binding) };
        }

        let constructor = self.constructor(enum_name);
        if self.is_unit() {
            quote! { #chain.to(#constructor).boxed() }
        } else {
            quote! { #chain.map(|#pattern| #constructor).boxed() }
        }
    }
}

/// Generates the body of `HasParser::parser` for a type enum.
///
/// An enum whose variants are all single identifiers is parsed with one
/// `select!`. Otherwise every variant gets its own parser and the variants
/// are tried longest format first, so a variant whose format is a prefix of
/// another's (e.g. `Boxed` and `Boxed[[{0}]]`) can't shadow it.
pub(super) fn parser_body(
    enum_name: &syn::Ident,
    variants: &[VariantFormat<'_>],
    crate_path: &syn::Path,
    label: &str,
) -> TokenStream {
    let identifiers: Option<Vec<&str>> = variants
        .iter()
        .map(VariantFormat::single_identifier)
        .collect();

    if let Some(identifiers) = identifiers {
        let select_arms = variants.iter().zip(identifiers).map(|(variant, ident)| {
            let variant_name = &variant.name;
            quote! {
                #crate_path::Token::Identifier(#ident) => #enum_name::#variant_name
            }
        });
        return quote! {
            use #crate_path::chumsky::prelude::*;
            select! {
                #(#select_arms),*
            }
            .labelled(#label)
            .boxed()
        };
    }

    let mut ordered: Vec<&VariantFormat<'_>> = variants.iter().collect();
    ordered.sort_by_key(|variant| Reverse(variant.length()));
    let parsers = ordered
        .iter()
        .map(|variant| variant.parser(enum_name, crate_path));
    quote! {
        use #crate_path::chumsky::prelude::*;
        choice([#(#parsers),*])
            .labelled(#label)
            .boxed()
    }
}
