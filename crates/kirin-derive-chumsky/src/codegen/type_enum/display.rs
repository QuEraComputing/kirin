//! `Display` generation for type enums.
//!
//! Literals are spaced with the statement printer's rules
//! ([`tokens_to_string_with_spacing`]), with the format escapes already mapped
//! to plain delimiters, so `Boxed[[{0}]]` prints as `Boxed[small]` and
//! `<{0}, {1}>` prints as `<small, large>`. Doubled delimiters such as the
//! `]]` in `Wrap[Boxed[small]]` need no space: the input lexer splits them
//! into single delimiters.

use proc_macro2::TokenStream;
use quote::quote;

use super::variant::{Piece, VariantFormat};
use crate::codegen::pretty_print::statement::tokens_to_string_with_spacing;

/// A piece of a variant's printed text.
enum Output {
    /// Text known when the macro expands.
    Text(String),
    /// A field printed with its `Display` impl.
    Field(syn::Ident),
}

impl VariantFormat<'_> {
    /// Lays out the printed text, following the statement printer's spacing.
    fn output(&self) -> Vec<Output> {
        let mut output: Vec<Output> = Vec::new();
        let mut push = |piece: Output| match (output.last_mut(), piece) {
            (Some(Output::Text(previous)), Output::Text(text)) => previous.push_str(&text),
            (_, piece) => output.push(piece),
        };

        for (i, piece) in self.pieces.iter().enumerate() {
            let prev_is_field = i > 0 && matches!(self.pieces[i - 1], Piece::Field(_));
            let next_is_field = matches!(self.pieces.get(i + 1), Some(Piece::Field(_)));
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
                    push(Output::Field(self.fields[*position].binding.clone()));
                }
            }
        }
        output
    }

    /// Generates the `Display` match arm for this variant.
    fn display_arm(&self, enum_name: &syn::Ident) -> TokenStream {
        let pattern = self.constructor(enum_name);
        let output = self.output();
        if let [Output::Text(text)] = output.as_slice() {
            return quote! { #pattern => f.write_str(#text), };
        }

        let (last, rest) = output
            .split_last()
            .expect("a type enum format is not empty");
        let write = |piece: &Output| match piece {
            Output::Text(text) => quote! { f.write_str(#text) },
            Output::Field(binding) => quote! { ::core::write!(f, "{}", #binding) },
        };
        let rest = rest.iter().map(write);
        let last = write(last);
        quote! {
            #pattern => {
                #(#rest?;)*
                #last
            }
        }
    }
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
