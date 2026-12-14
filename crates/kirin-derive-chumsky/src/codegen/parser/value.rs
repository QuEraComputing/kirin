//! Value records use the same formats and field parsers as statements.
//! The record is itself the AST, so there is no IR emission step.
use crate::{ChumskyLayout, codegen::Syntax};
use kirin_derive_toolkit::ir::{Data, Input, fields::FieldCategory};
use proc_macro2::TokenStream;
use quote::quote;

impl Syntax<'_> {
    pub fn generate_value_parser(&self, input: &Input<ChumskyLayout>) -> syn::Result<TokenStream> {
        let items = match &input.data {
            Data::Struct(data) => std::slice::from_ref(&data.0),
            Data::Enum(data) => data.variants.as_slice(),
        };
        for stmt in items {
            if stmt.wraps.is_some()
                || self.statements[&stmt.name]
                    .fields
                    .iter()
                    .any(|field| field.category() != FieldCategory::Value || field.has_default())
            {
                return Err(syn::Error::new(
                    stmt.name.span(),
                    "`#[chumsky(value)]` requires ordinary parsed fields without IR defaults or wrappers",
                ));
            }
        }

        let mut generics = input.generics.clone();
        if !generics.lifetimes().any(|lt| lt.lifetime.ident == "t") {
            generics.params.insert(0, syn::parse_quote!('t));
        }

        let path = &self.crate_path;
        let name = &input.name;
        let (impl_generics, _, where_clause) = generics.split_for_impl();
        let (_, ty_generics, _) = input.generics.split_for_impl();
        let parser = self.generate_dialect_parser_body(input, name, path);

        Ok(quote! {
            #[automatically_derived]
            impl #impl_generics #path::HasParser<'t> for #name #ty_generics #where_clause {
                type Output = Self;

                fn parser<__I: #path::TokenInput<'t>>() -> #path::BoxedParser<'t, __I, Self> {
                    use #path::chumsky::prelude::*;
                    let namespace: &[&'static str] = &[];
                    #parser.boxed()
                }
            }
        })
    }
}
