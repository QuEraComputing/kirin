//! `HasParser` body generation for type enums.

use std::cmp::Reverse;

use proc_macro2::TokenStream;
use quote::quote;

use super::variant::{Piece, TrailingOptional, VariantFormat};

impl VariantFormat<'_> {
    /// The number of input tokens the variant matches at full length, counting
    /// each field as one (including every part of a trailing optional section).
    fn length(&self) -> usize {
        let mut length = pieces_length(&self.pieces);
        if let Some(optional) = &self.optional {
            length += 2; // `[` `]`
            for (index, part) in optional.parts.iter().enumerate() {
                if index > 0 {
                    length += 1; // `,`
                }
                length += pieces_length(part);
            }
        }
        length
    }

    /// Returns whether the variant's format starts with a field.
    fn starts_with_field(&self) -> bool {
        matches!(self.pieces.first(), Some(Piece::Field(_)))
    }

    /// Generates a parser for this variant.
    fn parser(&self, enum_name: &syn::Ident, crate_path: &syn::Path) -> TokenStream {
        let constructor = self.constructor(enum_name);
        let Some(optional) = &self.optional else {
            return plain_pieces_parser(
                &self.pieces,
                &self.fields,
                constructor,
                self.is_unit(),
                crate_path,
            );
        };

        let optional_indices: Vec<_> = self.optional_field_indices().collect();
        let default_lets: Vec<_> = optional_indices
            .iter()
            .map(|position| {
                let binding = &self.fields[*position].binding;
                quote! { let mut #binding = ::core::default::Default::default(); }
            })
            .collect();
        let (section_parser, section_assign) =
            flat_optional_section(optional, &self.fields, crate_path);

        if self.pieces.is_empty() {
            quote! {
                #section_parser
                    .or_not()
                    .map(|__section| {
                        #(#default_lets)*
                        if let Some(__section) = __section {
                            #section_assign
                        }
                        #constructor
                    })
                    .boxed()
            }
        } else {
            let (prefix, prefix_pat, has_fields) =
                pieces_then_chain(&self.pieces, &self.fields, crate_path);
            if !has_fields {
                quote! {
                    #prefix
                        .then(#section_parser.or_not())
                        .map(|(_, __section)| {
                            #(#default_lets)*
                            if let Some(__section) = __section {
                                #section_assign
                            }
                            #constructor
                        })
                        .boxed()
                }
            } else {
                quote! {
                    #prefix
                        .then(#section_parser.or_not())
                        .map(|(#prefix_pat, __section)| {
                            #(#default_lets)*
                            if let Some(__section) = __section {
                                #section_assign
                            }
                            #constructor
                        })
                        .boxed()
                }
            }
        }
    }
}

fn plain_pieces_parser(
    pieces: &[Piece<'_>],
    fields: &[super::variant::VariantField],
    constructor: TokenStream,
    is_unit: bool,
    crate_path: &syn::Path,
) -> TokenStream {
    let (chain, pattern, has_fields) = pieces_then_chain(pieces, fields, crate_path);
    if is_unit || !has_fields {
        quote! { #chain.to(#constructor).boxed() }
    } else {
        quote! { #chain.map(|#pattern| #constructor).boxed() }
    }
}

/// `(parser, nest_pattern, has_field_bindings)`.
fn pieces_then_chain(
    pieces: &[Piece<'_>],
    fields: &[super::variant::VariantField],
    crate_path: &syn::Path,
) -> (TokenStream, TokenStream, bool) {
    let mut parts: Vec<(TokenStream, TokenStream)> = Vec::new();
    let mut has_fields = false;
    for piece in pieces {
        match piece {
            Piece::Literal(tokens) => {
                parts.extend(
                    tokens.iter().map(|token| {
                        (quote! { just(#crate_path::#token).ignored() }, quote! { _ })
                    }),
                );
            }
            Piece::Field(position) => {
                has_fields = true;
                let field = &fields[*position];
                let ty = &field.ty;
                let binding = &field.binding;
                parts.push((
                    quote! { <#ty as #crate_path::HasParser<'t>>::parser::<__I>() },
                    quote! { #binding },
                ));
            }
        }
    }

    if parts.is_empty() {
        return (quote! { empty() }, quote! { () }, false);
    }

    let mut parts = parts.into_iter();
    let (mut chain, mut pattern) = parts.next().expect("non-empty");
    for (parser, binding) in parts {
        chain = quote! { #chain.then(#parser) };
        pattern = quote! { (#pattern, #binding) };
    }
    (chain, pattern, has_fields)
}

/// Parser for `[ part (, part)* ]` yielding a tuple of per-part values
/// (`T` or `(T, …)`), with omitted trailing parts as `None` nested options…
/// Flattened to: parse as many parts as present, return `Vec` of optional
/// part values by index via a fixed-arity Option nest.
///
/// Returns `(parser, assign_stmts)` where assign_stmts moves parsed values
/// into the `mut` field bindings.
fn flat_optional_section(
    optional: &TrailingOptional<'_>,
    fields: &[super::variant::VariantField],
    crate_path: &syn::Path,
) -> (TokenStream, TokenStream) {
    let n = optional.parts.len();
    let part_parsers: Vec<_> = optional
        .parts
        .iter()
        .map(|part| part_value_parser(part, fields, crate_path))
        .collect();

    // Build: part0.then( (comma.then(part1.then( (comma.then(part2).or_not()) )).or_not()) )
    let mut inner = part_parsers[n - 1].clone();
    for index in (0..n - 1).rev() {
        let part = &part_parsers[index];
        inner = quote! {
            #part.then(
                just(#crate_path::Token::Comma)
                    .ignored()
                    .then(#inner)
                    .or_not()
            )
        };
    }

    let parser = quote! {
        just(#crate_path::Token::LBracket)
            .ignored()
            .then(#inner)
            .then(just(#crate_path::Token::RBracket).ignored())
            .map(|((_, __parts), _)| __parts)
    };

    // Destructure nested (p0, Option<((), rest)>) and assign fields.
    let assign = nested_assign(&optional.parts, fields, 0, quote! { __section });
    (parser, assign)
}

fn nested_assign(
    parts: &[Vec<Piece<'_>>],
    fields: &[super::variant::VariantField],
    index: usize,
    expr: TokenStream,
) -> TokenStream {
    let part_fields: Vec<_> = parts[index]
        .iter()
        .filter_map(|piece| match piece {
            Piece::Field(position) => Some(*position),
            Piece::Literal(_) => None,
        })
        .collect();

    let assign_part = assign_part_fields(&part_fields, fields, quote! { __part });

    if index + 1 == parts.len() {
        quote! {
            let __part = #expr;
            #assign_part
        }
    } else {
        let rest = nested_assign(parts, fields, index + 1, quote! { __rest });
        quote! {
            let (__part, __opt) = #expr;
            #assign_part
            if let Some((_, __rest)) = __opt {
                #rest
            }
        }
    }
}

fn assign_part_fields(
    positions: &[usize],
    fields: &[super::variant::VariantField],
    value: TokenStream,
) -> TokenStream {
    if positions.is_empty() {
        return quote! {};
    }
    if positions.len() == 1 {
        let binding = &fields[positions[0]].binding;
        quote! { #binding = #value; }
    } else {
        let assigns: Vec<_> = positions
            .iter()
            .enumerate()
            .map(|(i, position)| {
                let binding = &fields[*position].binding;
                let idx = syn::Index::from(i);
                quote! { #binding = #value.#idx; }
            })
            .collect();
        quote! { #(#assigns)* }
    }
}

/// A part is the literal/field sequence or, failing that, `?` (all fields
/// Default).
fn part_value_parser(
    part: &[Piece<'_>],
    fields: &[super::variant::VariantField],
    crate_path: &syn::Path,
) -> TokenStream {
    let positions: Vec<_> = part
        .iter()
        .filter_map(|piece| match piece {
            Piece::Field(position) => Some(*position),
            Piece::Literal(_) => None,
        })
        .collect();

    let defaults: Vec<_> = positions
        .iter()
        .map(|position| {
            let ty = &fields[*position].ty;
            quote! { <#ty as ::core::default::Default>::default() }
        })
        .collect();
    let default_value = if positions.len() == 1 {
        quote! { #(#defaults)* }
    } else {
        quote! { (#(#defaults),*) }
    };
    let question = quote! {
        just(#crate_path::Token::QuestionMark)
            .ignored()
            .to(#default_value)
    };

    let (full_chain, full_pat, _) = pieces_then_chain(part, fields, crate_path);
    let field_bindings: Vec<_> = positions
        .iter()
        .map(|position| &fields[*position].binding)
        .collect();
    let value = if positions.len() == 1 {
        let b = field_bindings[0];
        quote! { #b }
    } else {
        quote! { (#(#field_bindings),*) }
    };
    let full = quote! {
        #full_chain.map(|#full_pat| #value)
    };

    // The fields go first: a field whose own text starts with `?`, such as a
    // list `?, x`, must not stop after the `?`. The bare `?` is the fallback.
    quote! { #full.or(#question) }
}

fn pieces_length(pieces: &[Piece<'_>]) -> usize {
    pieces
        .iter()
        .map(|piece| match piece {
            Piece::Literal(tokens) => tokens.len(),
            Piece::Field(_) => 1,
        })
        .sum()
}

/// Generates the body of `HasParser::parser` for a type enum.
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
    let label = (!variants.iter().any(VariantFormat::starts_with_field))
        .then(|| quote! { .labelled(#label) });
    quote! {
        use #crate_path::chumsky::prelude::*;
        choice([#(#parsers),*])
            #label
            .boxed()
    }
}
