//! `Display` generation for type enums.
//!
//! Literals are spaced with the statement printer's rules
//! ([`tokens_to_string_with_spacing`]), with the format escapes already mapped
//! to plain delimiters, so `Boxed[[{0}]]` prints as `Boxed[small]` and
//! `<{0}, {1}>` prints as `<small, large>`. Doubled delimiters such as the
//! `]]` in `Wrap[Boxed[small]]` need no space: the input lexer splits them
//! into single delimiters. A trailing `[...]` optional section (RFC 0005)
//! omits the longest trailing run of default parts and prints `?` for a
//! non-trailing default field.

use proc_macro2::TokenStream;
use quote::quote;

use super::variant::{Piece, VariantFormat};
use crate::codegen::spacing::tokens_to_string_with_spacing;

/// A piece of a variant's printed text.
enum Output {
    /// Text known when the macro expands.
    Text(String),
    /// A field printed with its `Display` impl.
    Field(syn::Ident),
}

impl VariantFormat<'_> {
    /// Lays out the printed text of the mandatory prefix.
    fn prefix_output(&self) -> Vec<Output> {
        layout_pieces(&self.pieces, &self.fields)
    }

    /// Generates the `Display` match arm for this variant.
    fn display_arm(&self, enum_name: &syn::Ident) -> TokenStream {
        let pattern = self.constructor(enum_name);
        let Some(optional) = &self.optional else {
            return plain_display_arm(pattern, &self.prefix_output());
        };

        let prefix = write_outputs(&self.prefix_output());
        let part_defaults: Vec<_> = optional
            .parts
            .iter()
            .enumerate()
            .map(|(part_index, part)| {
                let field_checks: Vec<_> = part
                    .iter()
                    .filter_map(|piece| match piece {
                        Piece::Field(position) => {
                            let binding = &self.fields[*position].binding;
                            let ty = &self.fields[*position].ty;
                            Some(quote! {
                                *#binding == <#ty as ::core::default::Default>::default()
                            })
                        }
                        Piece::Literal(_) => None,
                    })
                    .collect();
                let name = quote::format_ident!("__part{}_default", part_index);
                let check = if field_checks.is_empty() {
                    quote! { true }
                } else {
                    quote! { #(#field_checks)&&* }
                };
                let stmt = quote! { let #name = #check; };
                (name, stmt)
            })
            .collect();

        let default_lets: Vec<_> = part_defaults.iter().map(|(_, stmt)| stmt.clone()).collect();
        let default_flags: Vec<_> = part_defaults.iter().map(|(name, _)| name.clone()).collect();
        let n = optional.parts.len();

        // keep = number of leading parts to print after dropping trailing defaults
        // Drop the longest trailing run of default parts. Nest so the last
        // part is checked outermost: if !p2 { 3 } else if !p1 { 2 } else …
        let keep_expr = {
            let mut chain = quote! { 0usize };
            for keep in 1..=n {
                let flag = &default_flags[keep - 1];
                chain = quote! { if !#flag { #keep } else { #chain } };
            }
            chain
        };

        let print_parts: Vec<_> = optional
            .parts
            .iter()
            .enumerate()
            .map(|(part_index, part)| {
                let print_part = print_optional_part(part, &self.fields);
                let idx = part_index;
                quote! {
                    if __keep > #idx {
                        if #idx > 0 {
                            f.write_str(", ")?;
                        }
                        #print_part
                    }
                }
            })
            .collect();

        quote! {
            #pattern => {
                #prefix
                #(#default_lets)*
                let __keep = #keep_expr;
                if __keep > 0 {
                    f.write_str("[")?;
                    #(#print_parts)*
                    f.write_str("]")?;
                }
                ::core::result::Result::Ok(())
            }
        }
    }
}

fn print_optional_part(part: &[Piece<'_>], fields: &[super::variant::VariantField]) -> TokenStream {
    let mut stmts = Vec::new();
    for (i, piece) in part.iter().enumerate() {
        let prev_is_field = i > 0 && matches!(part[i - 1], Piece::Field(_));
        let next_is_field = matches!(part.get(i + 1), Some(Piece::Field(_)));
        match piece {
            Piece::Literal(tokens) => {
                let text = tokens_to_string_with_spacing(tokens, prev_is_field, next_is_field);
                if !text.is_empty() {
                    stmts.push(quote! { f.write_str(#text)?; });
                }
            }
            Piece::Field(position) => {
                let binding = &fields[*position].binding;
                if prev_is_field {
                    stmts.push(quote! { f.write_str(" ")?; });
                }
                let ty = &fields[*position].ty;
                stmts.push(quote! {
                    if *#binding == <#ty as ::core::default::Default>::default() {
                        f.write_str("?")?;
                    } else {
                        ::core::write!(f, "{}", #binding)?;
                    }
                });
            }
        }
    }
    quote! { #(#stmts)* }
}

fn layout_pieces(pieces: &[Piece<'_>], fields: &[super::variant::VariantField]) -> Vec<Output> {
    let mut output: Vec<Output> = Vec::new();
    let mut push = |piece: Output| match (output.last_mut(), piece) {
        (Some(Output::Text(previous)), Output::Text(text)) => previous.push_str(&text),
        (_, piece) => output.push(piece),
    };

    for (i, piece) in pieces.iter().enumerate() {
        let prev_is_field = i > 0 && matches!(pieces[i - 1], Piece::Field(_));
        let next_is_field = matches!(pieces.get(i + 1), Some(Piece::Field(_)));
        match piece {
            Piece::Literal(tokens) => push(Output::Text(tokens_to_string_with_spacing(
                tokens,
                prev_is_field,
                next_is_field,
            ))),
            Piece::Field(position) => {
                if prev_is_field {
                    push(Output::Text(" ".to_string()));
                }
                push(Output::Field(fields[*position].binding.clone()));
            }
        }
    }
    output
}

fn plain_display_arm(pattern: TokenStream, output: &[Output]) -> TokenStream {
    if let [Output::Text(text)] = output {
        return quote! { #pattern => f.write_str(#text), };
    }
    if output.is_empty() {
        return quote! { #pattern => ::core::result::Result::Ok(()), };
    }
    let body = write_outputs(output);
    quote! {
        #pattern => {
            #body
            ::core::result::Result::Ok(())
        }
    }
}

fn write_outputs(output: &[Output]) -> TokenStream {
    if output.is_empty() {
        return quote! {};
    }
    let writes: Vec<_> = output
        .iter()
        .map(|piece| match piece {
            Output::Text(text) => quote! { f.write_str(#text)?; },
            Output::Field(binding) => quote! { ::core::write!(f, "{}", #binding)?; },
        })
        .collect();
    quote! { #(#writes)* }
}

/// Generates the body of `Display::fmt` for a type enum.
pub(super) fn display_body(
    enum_name: &syn::Ident,
    variants: &[VariantFormat<'_>],
    has_hidden_variants: bool,
) -> TokenStream {
    let arms = variants
        .iter()
        .map(|variant| variant.display_arm(enum_name));
    let hidden_arm = has_hidden_variants.then(|| quote! { _ => unreachable!(), });
    quote! {
        match self {
            #(#arms)*
            #hidden_arm
        }
    }
}
