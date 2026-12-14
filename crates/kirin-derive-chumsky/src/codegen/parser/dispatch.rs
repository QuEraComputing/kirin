//! Group consecutive keyword alternatives without crossing a wrapper or a
//! field-led statement. Preserve declaration order for overlapping formats.
use crate::ChumskyLayout;
use crate::codegen::Syntax;
use crate::format::{FormatElement, FormatOption};
use crate::validation::validate_format;
use kirin_derive_toolkit::ir::DataEnum;
use kirin_derive_toolkit::ir::fields::{Collection, FieldCategory};
use kirin_lexer::Token;
use proc_macro2::TokenStream;
use quote::quote;

impl Syntax<'_> {
    pub(super) fn keyword_groups(
        &self,
        data: &DataEnum<ChumskyLayout>,
        parsers: Vec<TokenStream>,
    ) -> Vec<TokenStream> {
        let path = &self.crate_path;
        let variants = data
            .variants
            .iter()
            .zip(parsers)
            .map(|(variant, parser)| {
                let head = self.statements.get(&variant.name).and_then(|syntax| {
                    let format = syntax.format.as_ref()?;
                    let [FormatElement::Keyword(keyword), rest @ ..] = format.elements() else {
                        return None;
                    };
                    let suffix = match rest.first() {
                        Some(FormatElement::Token { tokens, .. }) => match tokens.as_slice() {
                            [Token::Dot, Token::Identifier(s), ..] => Some(*s),
                            _ => None,
                        },
                        _ => None,
                    };
                    let fixed = syntax.fixed_results;
                    let results = if syntax.variadic {
                        quote!(#fixed..)
                    } else {
                        quote!(#fixed)
                    };
                    // Counting result types fails at the statement start.
                    let counts_types =
                        validate_format(variant, format, &syntax.fields).map_or(true, |v| {
                            v.occurrences.iter().any(|occ| {
                                occ.field.category() == FieldCategory::Result
                                    && occ.field.collection == Collection::Vec
                                    && matches!(occ.option, FormatOption::Type)
                            })
                        });
                    Some(Head {
                        keyword,
                        suffix,
                        results,
                        counts_types,
                    })
                });
                (head, parser)
            })
            .collect::<Vec<_>>();
        let mut out = Vec::new();
        let mut rest = variants.as_slice();
        while !rest.is_empty() {
            let n = rest.iter().take_while(|(head, _)| head.is_some()).count();
            let (run, after) = rest.split_at(n);
            let trailing = after.iter().take_while(|(head, _)| head.is_none()).count();
            let (tail, remaining) = after.split_at(trailing);
            rest = remaining;
            if run.len() < 4 {
                out.extend(run.iter().chain(tail).map(|(_, parser)| parser.clone()));
                continue;
            }
            // The first arm that matches is the first variant that can
            // parse the head. A variant fails beyond the head, where no
            // earlier variant reaches, unless it may stop right after its
            // keyword while an earlier one still matches a dotted suffix.
            let arms = run.iter().enumerate().map(|(i, (head, _))| {
                let Head {
                    keyword,
                    suffix,
                    results,
                    counts_types,
                } = head.as_ref().unwrap();
                let shadowed = suffix.is_none()
                    && run[..i].iter().any(|(earlier, _)| {
                        let earlier = earlier.as_ref().unwrap();
                        earlier.keyword == *keyword && earlier.suffix.is_some()
                    });
                // Counting result types runs through `try_map`, which drops
                // the errors recorded before it when it fails. An earlier
                // such variant must run first, as in ordered choice.
                let erases = run[..i]
                    .iter()
                    .any(|(earlier, _)| earlier.as_ref().unwrap().counts_types);
                let unchecked = !shadowed && !counts_types && !erases;
                let suffix = suffix.map_or(quote!(_), |name| quote!(Some(#name)));
                quote!((#keyword, #suffix, #results) => Some((#i, #unchecked)),)
            });
            let parsers = run.iter().map(|(_, p)| p);
            let tail = tail.iter().map(|(_, p)| p);
            out.push(quote! {
                #path::keyword_choice(namespace, {
                    #[allow(unreachable_patterns)]
                    fn select(
                        key: &str,
                        suffix: ::core::option::Option<&str>,
                        results: usize,
                    ) -> ::core::option::Option<(usize, bool)> {
                        match (key, suffix, results) {
                            #(#arms)*
                            _ => None,
                        }
                    }
                    select
                }, vec![#(#parsers.boxed()),*], vec![#(#tail.boxed()),*])
            });
        }
        out
    }
}

/// What a keyword variant expects before its own syntax.
struct Head<'a> {
    keyword: &'a str,
    suffix: Option<&'a str>,
    /// A pattern for the number of result names.
    results: TokenStream,
    counts_types: bool,
}
