use kirin_derive_toolkit::ir::fields::FieldInfo;
use proc_macro2::TokenStream;
use quote::quote;

use crate::ChumskyLayout;

use crate::codegen::Syntax;

impl Syntax<'_> {
    pub(super) fn generate_struct_emit(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        stmt: &kirin_derive_toolkit::ir::Statement<ChumskyLayout>,
        original_name: &syn::Ident,
        original_ty_generics: &syn::TypeGenerics<'_>,
        variant_name: Option<&syn::Ident>,
    ) -> TokenStream {
        let syntax = &self.statements[&stmt.name];
        let ast_fields = syntax.ast_fields();

        let (pattern, emit_calls, constructor) = self.build_emit_components(
            ir_input,
            stmt,
            original_name,
            variant_name,
            &syntax.fields,
            &ast_fields,
            true,
        );

        quote! {
            let #pattern = self;
            #emit_calls
            let dialect_variant: #original_name #original_ty_generics = #constructor;
            Ok(dialect_variant)
        }
    }

    pub(super) fn build_emit_components(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        stmt: &kirin_derive_toolkit::ir::Statement<ChumskyLayout>,
        original_name: &syn::Ident,
        variant_name: Option<&syn::Ident>,
        collected: &[FieldInfo<ChumskyLayout>],
        ast_fields: &[&FieldInfo<ChumskyLayout>],
        is_struct: bool,
    ) -> (TokenStream, TokenStream, TokenStream) {
        let is_tuple = stmt.is_tuple_style();
        let isolated = &self.statements[&stmt.name].isolated;
        if is_tuple {
            let mut sorted_ast_fields: Vec<_> = ast_fields.to_vec();
            sorted_ast_fields.sort_by_key(|f| f.index);

            let field_vars: Vec<_> = sorted_ast_fields
                .iter()
                .map(|f| syn::Ident::new(&format!("f{}", f.index), proc_macro2::Span::call_site()))
                .collect();

            let pattern = if is_struct {
                quote! { Self(#(#field_vars),*) }
            } else {
                quote! { #(#field_vars),* }
            };

            let emit_calls = self.generate_field_emit_calls(
                &sorted_ast_fields,
                &field_vars,
                &ir_input.generics,
                isolated,
            );

            let constructor = self.generate_dialect_constructor_with_defaults(
                original_name,
                variant_name,
                collected,
                &sorted_ast_fields,
                &field_vars,
                true,
            );

            (pattern, emit_calls, constructor)
        } else {
            let field_vars: Vec<_> = ast_fields
                .iter()
                .map(|f| {
                    let ident = f.ident.as_ref().unwrap();
                    syn::Ident::new(&format!("f_{}", ident), proc_macro2::Span::call_site())
                })
                .collect();

            let pat: Vec<_> = ast_fields
                .iter()
                .zip(&field_vars)
                .map(|(f, b)| {
                    let orig = f.ident.as_ref().unwrap();
                    quote! { #orig: #b }
                })
                .collect();

            let pattern = if is_struct {
                quote! { Self { #(#pat,)* .. } }
            } else {
                quote! { #(#pat),* }
            };

            let emit_calls = self.generate_field_emit_calls(
                ast_fields,
                &field_vars,
                &ir_input.generics,
                isolated,
            );

            let constructor = self.generate_dialect_constructor_with_defaults(
                original_name,
                variant_name,
                collected,
                ast_fields,
                &field_vars,
                false,
            );

            (pattern, emit_calls, constructor)
        }
    }
}
