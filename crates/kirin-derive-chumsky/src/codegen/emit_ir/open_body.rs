//! `open_body`: emit the header of a statement's `index`-th body. The parse
//! driver emits the body's statements, then hands the finished bodies to
//! `emit_with` in the same order.
use kirin_derive_toolkit::ir::fields::{FieldCategory, FieldInfo};
use kirin_derive_toolkit::ir::{DataEnum, Statement, VariantRef};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::ChumskyLayout;
use crate::codegen::Syntax;

impl Syntax<'_> {
    pub(super) fn generate_struct_open_body(&self, stmt: &Statement<ChumskyLayout>) -> TokenStream {
        let (pattern, arms) = self.open_body_arms(stmt, quote!(Self));
        quote! {
            let #pattern = self;
            match index { #arms _ => Ok(None) }
        }
    }

    pub(super) fn generate_enum_open_body(
        &self,
        data: &DataEnum<ChumskyLayout>,
        ast_name: &syn::Ident,
    ) -> TokenStream {
        let crate_path = &self.crate_path;
        let arms = data.iter_variants().map(|variant| match variant {
            VariantRef::Wrapper { name, wrapper, .. } => {
                let wrapped = &wrapper.ty;
                quote! {
                    #ast_name::#name(inner) => {
                        <#wrapped as #crate_path::HasDialectEmitIR<'t, __Language>>::open_body(inner, index, ctx)
                    }
                }
            }
            VariantRef::Regular { name, stmt } => {
                let (pattern, arms) = self.open_body_arms(stmt, quote!(#ast_name::#name));
                quote! { #pattern => match index { #arms _ => Ok(None) }, }
            }
        });
        quote! {
            #[allow(unreachable_patterns)]
            match self { #(#arms)* _ => unreachable!() }
        }
    }

    /// The body fields of `stmt` in the order `emit_with` takes them back.
    pub(super) fn body_fields<'f>(
        fields: &[&'f FieldInfo<ChumskyLayout>],
    ) -> Vec<&'f FieldInfo<ChumskyLayout>> {
        let mut bodies: Vec<_> = fields
            .iter()
            .copied()
            .filter(|field| {
                matches!(
                    field.category(),
                    FieldCategory::Block
                        | FieldCategory::CFG
                        | FieldCategory::DiGraph
                        | FieldCategory::UnGraph
                )
            })
            .collect();
        bodies.sort_by_key(|field| field.ident.as_ref().map(ToString::to_string));
        bodies
    }

    fn open_body_arms(
        &self,
        stmt: &Statement<ChumskyLayout>,
        path: TokenStream,
    ) -> (TokenStream, TokenStream) {
        let crate_path = &self.crate_path;
        let syntax = &self.statements[&stmt.name];
        let mut fields = syntax.ast_fields();
        let tuple = stmt.is_tuple_style();
        if tuple {
            fields.sort_by_key(|field| field.index);
        }
        let var = |field: &FieldInfo<ChumskyLayout>| format_ident!("f{}", field.index);
        let arms = Self::body_fields(&fields)
            .into_iter()
            .enumerate()
            .map(|(index, field)| {
                let var = var(field);
                let open = match field.category() {
                    FieldCategory::Block => quote! { #var.value.open(ctx) },
                    FieldCategory::DiGraph => {
                        let label = field
                            .ident
                            .as_ref()
                            .map_or_else(|| field.index.to_string(), ToString::to_string);
                        let scope = if syntax.isolated.contains(&field.index) {
                            quote!(#crate_path::GraphScope::Isolated)
                        } else {
                            quote!(#crate_path::GraphScope::Shared)
                        };
                        quote! { #var.open_field(ctx, #label, #scope) }
                    }
                    _ => quote! { #var.open(ctx) },
                };
                quote! { #index => #open.map(Some), }
            });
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
        (pattern, quote! { #(#arms)* })
    }
}
