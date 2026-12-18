//! Describe what each alternative's head admits, so a choice can try the
//! alternative a statement selects first and keep the result and the
//! diagnostics of ordered choice.
use crate::ChumskyLayout;
use crate::codegen::{Syntax, format_for_statement};
use crate::format::{FormatElement, FormatOption};
use crate::validation::validate_format;
use kirin_derive_toolkit::ir::fields::{Collection, FieldCategory};
use kirin_derive_toolkit::ir::{Data, DataEnum, Input, Statement};
use kirin_lexer::Token;
use proc_macro2::TokenStream;
use quote::quote;

impl Syntax<'_> {
    /// The `admits` method of the dialect's `HasDialectParser` impl.
    pub(super) fn dialect_admits(&self, input: &Input<ChumskyLayout>) -> TokenStream {
        let path = &self.crate_path;
        let body = match &input.data {
            Data::Struct(data) => self.route(input, &data.0),
            Data::Enum(data) => {
                let routes = data.variants.iter().map(|stmt| self.route(input, stmt));
                quote!(#path::Admission::choice([#(#routes),*]))
            }
        };
        quote! {
            #[inline]
            fn admits(
                head: &#path::StatementHead<'_>,
            ) -> ::core::option::Option<#path::Admission> {
                #body
            }
        }
    }

    /// Route an enum's alternatives by their heads, or `None` to keep a
    /// static ordered choice. Routing pays off for wrapped dialects, which
    /// are costly to try, and for many direct alternatives.
    pub(super) fn routed_choice(
        &self,
        input: &Input<ChumskyLayout>,
        data: &DataEnum<ChumskyLayout>,
        parsers: &[TokenStream],
    ) -> Option<TokenStream> {
        let path = &self.crate_path;
        let wraps = data.variants.iter().any(|v| v.wraps.is_some());
        let known = data
            .variants
            .iter()
            .filter(|v| v.wraps.is_some() || self.direct_head(v).is_some())
            .count();
        if data.variants.len() < 2 || known == 0 || !(wraps || known >= 4) {
            return None;
        }
        let routes = data.variants.iter().map(|stmt| self.route(input, stmt));
        Some(quote! {
            #path::routed_choice(
                namespace,
                &[#(|head: &#path::StatementHead<'_>| #routes),*],
                &[#(|namespace| #parsers.boxed()),*],
            )
        })
    }

    /// An expression of type `Option<Admission>` for one alternative, given
    /// `head: &StatementHead`.
    fn route(&self, input: &Input<ChumskyLayout>, stmt: &Statement<ChumskyLayout>) -> TokenStream {
        let path = &self.crate_path;
        if let Some(wrapper) = &stmt.wraps {
            let ty = &wrapper.ty;
            let head = match format_for_statement(input, stmt) {
                Some(namespace) => quote!(&head.enter(#namespace)),
                None => quote!(head),
            };
            return quote!(<#ty as #path::HasDialectParser<'t>>::admits(#head));
        }
        match self.direct_head(stmt) {
            Some(admission) => quote!(::core::option::Option::Some(#admission)),
            None => quote!(::core::option::Option::None),
        }
    }

    /// The admission of a direct statement whose format starts with its
    /// keyword or a literal token, as an expression over `head`.
    fn direct_head(&self, stmt: &Statement<ChumskyLayout>) -> Option<TokenStream> {
        let syntax = self.statements.get(&stmt.name)?;
        let format = syntax.format.as_ref()?;
        let fixed = syntax.fixed_results;
        let variadic = syntax.variadic;
        // Counting result types runs through `try_map`, which drops the
        // errors recorded before it when it fails.
        let erases = validate_format(stmt, format, &syntax.fields).map_or(true, |v| {
            v.occurrences.iter().any(|occ| {
                occ.field.category() == FieldCategory::Result
                    && occ.field.collection == Collection::Vec
                    && matches!(occ.option, FormatOption::Type)
            })
        });
        match format.elements() {
            [FormatElement::Keyword(keyword), rest @ ..] => {
                let suffix = match rest.first() {
                    Some(FormatElement::Token { tokens, .. }) => match tokens.as_slice() {
                        [Token::Dot, Token::Identifier(s), ..] => {
                            quote!(::core::option::Option::Some(#s))
                        }
                        _ => quote!(::core::option::Option::None),
                    },
                    _ => quote!(::core::option::Option::None),
                };
                Some(quote!(head.keyword(#keyword, #suffix, #fixed, #variadic, #erases)))
            }
            [FormatElement::Token { tokens, .. }, ..] => {
                // The leading `word(.word)*` of the literal; empty if it
                // starts with another token.
                let mut words = Vec::new();
                let mut rest = tokens.as_slice();
                while let [Token::Identifier(word), tail @ ..] = rest {
                    words.push(*word);
                    match tail {
                        [Token::Dot, next @ ..]
                            if matches!(next.first(), Some(Token::Identifier(_))) =>
                        {
                            rest = next
                        }
                        _ => break,
                    }
                }
                Some(quote!(head.literal(&[#(#words),*], #fixed, #variadic, #erases)))
            }
            _ => None,
        }
    }
}
