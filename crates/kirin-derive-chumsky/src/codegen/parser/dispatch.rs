//! Group consecutive keyword alternatives without crossing a wrapper or a
//! field-led statement. Preserve declaration order for overlapping formats.
use crate::ChumskyLayout;
use crate::codegen::Syntax;
use crate::format::FormatElement;
use kirin_derive_toolkit::ir::DataEnum;
use kirin_lexer::Token;
use proc_macro2::TokenStream;
use quote::quote;
use std::collections::HashSet;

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
                let head = self
                    .statements
                    .get(&variant.name)
                    .and_then(|s| s.format.as_ref())
                    .and_then(|format| {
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
                        Some((*keyword, suffix))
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
            let mut seen = HashSet::new();
            let arms = run.iter().enumerate().filter_map(|(i, (head, _))| {
                let (keyword, suffix) = head.unwrap();
                if seen.contains(&(keyword, None)) || !seen.insert((keyword, suffix)) {
                    return None;
                }
                let suffix = suffix.map_or(quote!(_), |name| quote!(Some(#name)));
                Some(quote!((#keyword,#suffix)=>Some(#i),))
            });
            let parsers = run.iter().map(|(_, p)| p);
            let tail = tail.iter().map(|(_, p)| p);
            out.push(quote! {
                #path::keyword_choice(namespace.len(), |key,suffix| match (key,suffix) {
                    #(#arms)*
                    _=>None,
                },vec![#(#parsers.boxed()),*],vec![#(#tail.boxed()),*])
            });
        }
        out
    }
}
