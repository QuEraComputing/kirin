//! The `HasRegions` implementation: every body field's regions, which the
//! parse driver parses after the statement.
use kirin_derive_toolkit::ir::fields::{Collection, FieldCategory, FieldInfo};
use kirin_derive_toolkit::ir::{Data, Input, Statement, VariantRef};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::ChumskyLayout;
use crate::codegen::Syntax;

impl Syntax<'_> {
    pub(super) fn generate_regions_impl(
        &self,
        ir_input: &Input<ChumskyLayout>,
        ast_name: &syn::Ident,
    ) -> TokenStream {
        let crate_path = &self.crate_path;
        let generics = self.shape.generics(&ir_input.generics);
        let (impl_generics, ty_generics, _) = generics.split_for_impl();
        let where_clause = self.ast_where_clause(ir_input);
        let body = match &ir_input.data {
            Data::Struct(data) => {
                let (pattern, pushes) = self.region_pushes(&data.0, quote!(Self));
                quote! { let #pattern = self; #pushes }
            }
            Data::Enum(data) => {
                let arms = data.iter_variants().map(|variant| match variant {
                    VariantRef::Wrapper { name, .. } => quote! {
                        #ast_name::#name(inner) => #crate_path::HasRegions::regions(inner, regions),
                    },
                    VariantRef::Regular { name, stmt } => {
                        let (pattern, pushes) = self.region_pushes(stmt, quote!(#ast_name::#name));
                        quote! { #pattern => { #pushes } }
                    }
                });
                quote! {
                    #[allow(unreachable_patterns)]
                    match self { #(#arms)* _ => {} }
                }
            }
        };
        quote! {
            #[automatically_derived]
            impl #impl_generics #crate_path::HasRegions for #ast_name #ty_generics #where_clause {
                #[allow(unused_variables)]
                fn regions(&self, regions: &mut ::std::vec::Vec<#crate_path::Region>) {
                    #body
                }
            }
        }
    }

    /// A pattern binding the statement's body fields, and the pushes of
    /// their regions in field order.
    fn region_pushes(
        &self,
        stmt: &Statement<ChumskyLayout>,
        path: TokenStream,
    ) -> (TokenStream, TokenStream) {
        let mut fields = self.statements[&stmt.name].ast_fields();
        let tuple = stmt.is_tuple_style();
        if tuple {
            fields.sort_by_key(|field| field.index);
        }
        let var = |field: &FieldInfo<ChumskyLayout>| format_ident!("f{}", field.index);
        let pushes = fields.iter().filter_map(|field| {
            let item = format_ident!("item");
            let push = match field.category() {
                FieldCategory::Block => quote! { regions.push(#item.value.body); },
                FieldCategory::CFG => quote! {
                    regions.extend(#item.blocks.iter().map(|block| block.value.body));
                },
                FieldCategory::DiGraph | FieldCategory::UnGraph => {
                    quote! { regions.push(#item.body); }
                }
                _ => return None,
            };
            let var = var(field);
            Some(match field.collection {
                Collection::Single => quote! { let #item = #var; #push },
                Collection::Option => quote! { if let Some(#item) = #var { #push } },
                Collection::Vec | Collection::Storage(_) => quote! { for #item in #var { #push } },
            })
        });
        let pushes = quote! { #(#pushes)* };
        let bound = fields.iter().map(|field| {
            let var = var(field);
            match &field.ident {
                Some(name) => quote! { #name: #var },
                None => quote! { #var },
            }
        });
        let pattern = if tuple {
            quote! { #path(#(#bound),*) }
        } else {
            quote! { #path { #(#bound,)* .. } }
        };
        (pattern, pushes)
    }
}
