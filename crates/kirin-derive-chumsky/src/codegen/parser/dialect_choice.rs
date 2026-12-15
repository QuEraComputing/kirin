//! Route a host's direct operations and trailing wrapped dialects together.
//! Only skip alternatives whose mandatory head rules out a match.
use crate::{ChumskyLayout, codegen::Syntax, format::FormatElement};
use kirin_derive_toolkit::ir::{Data, DataEnum, Input};
use kirin_lexer::Token;
use proc_macro2::TokenStream;
use quote::quote;

impl Syntax<'_> {
    /// A wrapper can rule out a keyword only if every alternative has a
    /// known head. Variadic type checks can discard earlier diagnostics.
    pub(super) fn dialect_heads(&self, input: &Input<ChumskyLayout>) -> Option<TokenStream> {
        let statements = match &input.data {
            Data::Struct(data) => std::slice::from_ref(&data.0),
            Data::Enum(data) => data.variants.as_slice(),
        };
        let mut heads = Vec::new();
        for stmt in statements {
            let syntax = self.statements.get(&stmt.name)?;
            let FormatElement::Keyword(key) = syntax.format.as_ref()?.elements().first()? else {
                return None;
            };
            if syntax.variadic {
                return None;
            }
            let n = syntax.fixed_results;
            heads.push(quote!((#key, #n)));
        }
        Some(quote! {
            const KEYWORD_HEADS: ::core::option::Option<&'static [(&'static str, usize)]> =
                ::core::option::Option::Some(&[#(#heads),*]);
        })
    }

    pub(super) fn host_choice(
        &self,
        input: &Input<ChumskyLayout>,
        data: &DataEnum<ChumskyLayout>,
        parsers: &[TokenStream],
    ) -> Option<TokenStream> {
        let path = &self.crate_path;
        let n = data.variants.len();
        let first = data.variants.iter().position(|v| v.wraps.is_some())?;
        // Leave leading wrappers and existing keyword groups to their own selectors.
        if first == 0 || n - first < 2 {
            return None;
        }
        let mut tests = Vec::new();
        let mut consecutive = 0;
        for (i, stmt) in data.variants[..first].iter().enumerate() {
            let syntax = &self.statements[&stmt.name];
            if syntax.variadic {
                return None;
            }
            let count = syntax.fixed_results;
            match syntax.format.as_ref()?.elements().first()? {
                FormatElement::Keyword(key) => {
                    consecutive += 1;
                    if consecutive >= 4 {
                        return None;
                    }
                    tests.push(quote! {
                        if key == #key && results == #count { return Some((#i, &[])); }
                    });
                }
                FormatElement::Token { tokens, .. } => {
                    // Literal-led statements can overlap (e.g. several fn body kinds).
                    // Keep their original choice and never route across an unknown head.
                    let Token::Identifier(key) = tokens.first()? else {
                        return None;
                    };
                    consecutive = 0;
                    tests.push(quote! { if key == #key { return None; } });
                }
                _ => return None,
            }
        }
        for (i, stmt) in data.variants.iter().enumerate().skip(first) {
            let ty = &stmt.wraps.as_ref()?.ty;
            let check = match crate::codegen::format_for_statement(input, stmt) {
                Some(ns) => quote!(key == #ns && heads.iter().any(|(_, n)| *n == results)),
                None => quote!(heads.contains(&(key, results))),
            };
            tests.push(quote! {
                let heads = <#ty as #path::HasDialectParser<'t>>::KEYWORD_HEADS?;
                if #check { return Some((#i, &[])); }
            });
        }
        // Literal identifiers do not consume a wrapper namespace. Apply this
        // selector only at the top level, preserving source order elsewhere.
        Some(quote! {
            #path::keyword_choice(namespace, #n, if namespace.is_empty() {
                |key, _, results| { #(#tests)* None }
            } else { |_, _, _| None }, &[#(|namespace| #parsers.boxed()),*])
        })
    }
}
