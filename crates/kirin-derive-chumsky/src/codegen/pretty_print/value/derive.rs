use kirin_derive_toolkit::ir::Data;
use kirin_derive_toolkit::prelude::darling::FromDeriveInput;
use proc_macro2::TokenStream;
use quote::quote;

use crate::{
    PrettyGlobalAttrs,
    codegen::{Syntax, parser::value_input},
};

use super::format::ValuePrinter;

pub(crate) fn derive_value_print(ast: syn::DeriveInput) -> syn::Result<TokenStream> {
    let pretty = PrettyGlobalAttrs::from_derive_input(&ast).map_err(syn::Error::from)?;
    let path = pretty
        .crate_path
        .unwrap_or_else(|| syn::parse_quote!(::kirin::pretty));
    let input = value_input(ast)?;
    let syntax = Syntax::new(&input)?;
    let statements = match &input.data {
        Data::Struct(data) => std::slice::from_ref(&data.0),
        Data::Enum(data) => data.variants.as_slice(),
    };
    let is_enum = matches!(input.data, Data::Enum(_));
    let mut bounds = Vec::new();
    let arms = statements
        .iter()
        .map(|stmt| {
            let variant = is_enum.then_some(&stmt.name);
            let target =
                variant.map_or_else(|| quote! { Self }, |variant| quote! { Self::#variant });
            ValuePrinter::arm(
                &input.name,
                stmt,
                &syntax.statements[&stmt.name],
                target,
                &path,
                &input.generics,
                &mut bounds,
            )
        })
        .collect::<syn::Result<Vec<_>>>()?;
    let hidden = matches!(&input.data, Data::Enum(data) if data.has_hidden_variants)
        .then(|| quote! { _ => unreachable!(), });

    let body = if is_enum && arms.is_empty() && hidden.is_none() {
        quote! { match *self {} }
    } else {
        quote! { match self { #(#arms)* #hidden } }
    };

    let mut generics = input.generics.clone();
    for ty in bounds {
        generics
            .make_where_clause()
            .predicates
            .push(syn::parse_quote!(#ty: ::core::fmt::Display));
    }
    syntax.expand_recursive_bounds(&input, &mut generics)?;
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
    let name = &input.name;
    Ok(quote! {
        #[automatically_derived]
        impl #impl_generics ::core::fmt::Display for #name #ty_generics #where_clause {
            fn fmt(&self, __formatter: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                #body
            }
        }

        #[automatically_derived]
        impl #impl_generics #path::PrettyPrintViaDisplay for #name #ty_generics #where_clause {}
    })
}
