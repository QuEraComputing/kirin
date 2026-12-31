use super::checks::{fields_as_values, reject_ir_attributes, rename_input_lifetime};
use crate::{ChumskyLayout, codegen::Syntax};
use kirin_derive_toolkit::ir::Input;
use proc_macro2::TokenStream;
use quote::quote;

/// Derive `HasParser<'t, Output = Self>` for a `#[chumsky(value)]` type.
///
/// The input lifetime is the type's only lifetime, whatever its name, or a
/// lifetime named `'t`; a type without one gets a fresh `'t`.
pub(crate) fn derive_value(ast: syn::DeriveInput) -> syn::Result<TokenStream> {
    let input = value_input(ast)?;
    let syntax = Syntax::new(&input)?;
    super::checks::check_left_recursion(&input, &syntax)?;
    syntax.generate_value_parser(&input)
}

pub(in crate::codegen) fn value_input(ast: syn::DeriveInput) -> syn::Result<Input<ChumskyLayout>> {
    let ast = rename_input_lifetime(ast)?;
    reject_ir_attributes(&ast)?;
    // The IR type is meaningless for a value. Supply one so that parsing the
    // shared input does not ask for it.
    let mut patched = ast.clone();
    patched.attrs.push(syn::parse_quote!(#[kirin(type = bool)]));
    let mut input =
        Input::<ChumskyLayout>::from_derive_input(&patched).map_err(syn::Error::from)?;
    if input.extra_attrs.isolated {
        return Err(syn::Error::new(
            ast.ident.span(),
            "`isolated` applies to a statement's graph bodies; a `#[chumsky(value)]` type has none",
        ));
    }
    fields_as_values(&ast, &mut input)?;
    Ok(input)
}

impl Syntax<'_> {
    fn generate_value_parser(&self, input: &Input<ChumskyLayout>) -> syn::Result<TokenStream> {
        let lt: syn::Lifetime = syn::parse_quote!('t);
        let path = &self.crate_path;
        let name = &input.name;
        let (_, ty_generics, _) = input.generics.split_for_impl();

        let mut generics = input.generics.clone();
        if !generics.lifetimes().any(|param| param.lifetime == lt) {
            generics.params.insert(0, syn::parse_quote!(#lt));
        }
        // Every bound the parser needs goes on the impl, so the type itself
        // stays free of parser bounds and of the input lifetime.
        let where_clause = generics.make_where_clause();
        where_clause.predicates.push(syn::parse_quote! {
            #name #ty_generics: ::core::clone::Clone
                + ::core::cmp::PartialEq
                + ::core::fmt::Debug
                + #lt
        });
        where_clause
            .predicates
            .extend(self.bounds.value_types_parse_into_themselves(&lt, input));
        self.expand_recursive_bounds(input, &mut generics)?;
        let (impl_generics, _, where_clause) = generics.split_for_impl();
        let parser = self.generate_dialect_parser_body(input, name, path);

        Ok(quote! {
            #[automatically_derived]
            impl #impl_generics #path::HasParser<#lt> for #name #ty_generics #where_clause {
                type Output = Self;

                fn parser<__I: #path::TokenInput<#lt>>() -> #path::BoxedParser<#lt, __I, Self> {
                    use #path::chumsky::prelude::Parser as _;
                    let namespace: &[&'static str] = &[];
                    #parser.boxed()
                }
            }
        })
    }
}
