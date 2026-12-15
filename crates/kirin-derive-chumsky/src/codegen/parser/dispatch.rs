//! Group consecutive keyword alternatives without crossing a wrapper or a
//! field-led statement. Preserve declaration order for overlapping formats.
use crate::ChumskyLayout;
use crate::codegen::Syntax;
use crate::format::FormatElement;
use kirin_derive_toolkit::ir::DataEnum;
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
                    Some(Head {
                        keyword,
                        suffix,
                        results,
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
            // parse the head. Each arm also lists the earlier variants that
            // must run before it, so errors come out as in ordered choice.
            // A variant fails beyond the head, where no earlier variant
            // reaches, unless it may stop right after its keyword while an
            // earlier one still matches a dotted suffix.
            let arms = run.iter().enumerate().map(|(i, (head, _))| {
                let Head {
                    keyword,
                    suffix,
                    results,
                } = head.as_ref().unwrap();
                let earlier = || {
                    run[..i]
                        .iter()
                        .map(|(h, _)| h.as_ref().unwrap())
                        .enumerate()
                };
                let shadowed = suffix.is_none()
                    && earlier().any(|(_, h)| h.keyword == *keyword && h.suffix.is_some());
                // Result arity checks use try_map_with, so failures keep
                // earlier errors and are recorded after the parsed syntax.
                let before: Vec<usize> = if shadowed {
                    // Other earlier variants fail at the keyword, before
                    // this one can stop.
                    earlier()
                        .filter(|(_, h)| h.keyword == *keyword)
                        .map(|(j, _)| j)
                        .collect()
                } else {
                    Vec::new()
                };
                let suffix = suffix.map_or(quote!(_), |name| quote!(Some(#name)));
                quote!((#keyword, #suffix, #results) => Some((#i, &[#(#before),*])),)
            });
            let n = run.len();
            let parsers = run.iter().chain(tail).map(|(_, p)| p);
            out.push(quote! {
                #path::keyword_choice(namespace, #n, {
                    #[allow(unreachable_patterns)]
                    fn select(
                        key: &str,
                        suffix: ::core::option::Option<&str>,
                        results: usize,
                    ) -> ::core::option::Option<(usize, &'static [usize])> {
                        match (key, suffix, results) {
                            #(#arms)*
                            _ => None,
                        }
                    }
                    select
                }, &[#(|namespace| #parsers.boxed()),*])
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
}
