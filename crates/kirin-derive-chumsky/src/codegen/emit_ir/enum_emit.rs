use kirin_derive_toolkit::codegen::ConstructorBuilder;
use kirin_derive_toolkit::ir::fields::{FieldCategory, FieldInfo};
use proc_macro2::TokenStream;
use quote::quote;

use crate::ChumskyLayout;

use crate::codegen::generate_enum_match;

use crate::codegen::Syntax;

impl Syntax<'_> {
    pub(super) fn generate_enum_emit(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        data: &kirin_derive_toolkit::ir::DataEnum<ChumskyLayout>,
        original_name: &syn::Ident,
        original_ty_generics: &syn::TypeGenerics<'_>,
        ast_name: &syn::Ident,
    ) -> TokenStream {
        let crate_path = &self.crate_path;
        let crate_path_for_match = crate_path.clone();
        generate_enum_match(
            ast_name,
            data,
            // The matching AST variant identifies the constructor, even for
            // mixed enums or two namespaces wrapping the same type.
            move |name, wrapper, _stmt| {
                let wrapped_ty = &wrapper.ty;
                let constructor = if wrapper.box_depth == 0 && wrapper.field.ident.is_none() {
                    quote!(#original_name::#name)
                } else {
                    let fields = wrapper.single_field(wrapper.store(quote!(value)));
                    quote!(|value| #original_name::#name #fields)
                };
                quote! {
                    <#wrapped_ty as #crate_path_for_match::HasDialectEmitIR<'t, __Language>>::emit_output(
                        inner,
                        ctx,
                        bodies,
                    ).map(#constructor)
                }
            },
            |name, variant| {
                self.generate_variant_emit(
                    ir_input,
                    variant,
                    original_name,
                    original_ty_generics,
                    ast_name,
                    name,
                )
            },
            false,
        )
    }

    fn generate_variant_emit(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        variant: &kirin_derive_toolkit::ir::Statement<ChumskyLayout>,
        original_name: &syn::Ident,
        original_ty_generics: &syn::TypeGenerics<'_>,
        ast_name: &syn::Ident,
        variant_name: &syn::Ident,
    ) -> TokenStream {
        let syntax = &self.statements[&variant.name];
        let ast_fields = syntax.ast_fields();
        let is_tuple = variant.is_tuple_style();

        let (pattern, emit_calls, constructor) = self.build_emit_components(
            ir_input,
            variant,
            original_name,
            Some(variant_name),
            &syntax.fields,
            &ast_fields,
            false,
        );

        let full_pattern = if ast_fields.is_empty() {
            if is_tuple {
                quote! { #ast_name::#variant_name }
            } else {
                quote! { #ast_name::#variant_name {} }
            }
        } else if is_tuple {
            quote! { #ast_name::#variant_name(#pattern) }
        } else {
            quote! { #ast_name::#variant_name { #pattern } }
        };

        quote! {
            #full_pattern => {
                #emit_calls
                let dialect_variant: #original_name #original_ty_generics = #constructor;
                Ok(dialect_variant)
            }
        }
    }

    pub(super) fn generate_dialect_constructor_with_defaults(
        &self,
        original_name: &syn::Ident,
        variant_name: Option<&syn::Ident>,
        all_fields: &[FieldInfo<ChumskyLayout>],
        ast_fields: &[&FieldInfo<ChumskyLayout>],
        field_vars: &[syn::Ident],
        is_tuple: bool,
    ) -> TokenStream {
        let ast_field_vars: std::collections::HashMap<usize, &syn::Ident> = ast_fields
            .iter()
            .zip(field_vars.iter())
            .map(|(f, v)| (f.index, v))
            .collect();

        let ctor = match variant_name {
            Some(v) => ConstructorBuilder::new_variant(original_name, v, is_tuple),
            None => ConstructorBuilder::new_struct(original_name, is_tuple),
        };

        ctor.build(all_fields, |field| {
            if let Some(var) = ast_field_vars.get(&field.index) {
                let emitted_var =
                    syn::Ident::new(&format!("{}_ir", var), proc_macro2::Span::call_site());

                match field.category() {
                    FieldCategory::Value => {
                        quote! { #emitted_var }
                    }
                    _ => {
                        quote! { #emitted_var.into() }
                    }
                }
            } else if let Some(default_value) = field.default_value() {
                let default_expr = default_value.to_expr();
                quote! { #default_expr }
            } else {
                quote! { ::core::default::Default::default() }
            }
        })
    }
}
