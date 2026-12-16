use kirin_derive_toolkit::ir::fields::{FieldCategory, FieldInfo};
use proc_macro2::TokenStream;
use quote::quote;

use crate::ChumskyLayout;
use crate::attribute::Attribute;

use crate::codegen::Syntax;

impl Syntax<'_> {
    pub(super) fn generate_field_emit_calls(
        &self,
        ast_fields: &[&FieldInfo<ChumskyLayout>],
        field_vars: &[syn::Ident],
        generics: &syn::Generics,
    ) -> TokenStream {
        let crate_path = &self.crate_path;

        // Keep field-to-variable pairs intact. A statement cannot see its
        // own results. Bodies arrive in the order `open_body` opened them.
        // Named fields use a stable tie-breaker independent of declaration order.
        let mut ordered: Vec<_> = ast_fields.iter().zip(field_vars).collect();
        ordered.sort_by_key(|(field, _)| {
            let phase = match field.category() {
                FieldCategory::Result => 2,
                FieldCategory::Block
                | FieldCategory::CFG
                | FieldCategory::DiGraph
                | FieldCategory::UnGraph => 1,
                _ => 0,
            };
            (phase, field.ident.as_ref().map(ToString::to_string))
        });
        let emit_stmts: Vec<_> = ordered.into_iter()
            .map(|(field, var)| {
                let emitted_var =
                    syn::Ident::new(&format!("{}_ir", var), proc_macro2::Span::call_site());

                match field.category() {
                    FieldCategory::Value => {
                        let attribute = Attribute::of(field).expect("attribute field");
                        if attribute.uses_emit_ir(generics) {
                            quote! {
                                let #emitted_var = #crate_path::EmitIR::emit(#var, ctx)?;
                            }
                        } else {
                            let ty = attribute.ty;
                            quote! {
                                let #emitted_var = <#ty as #crate_path::EmitDefaultField<'t, _, _>>::emit_default_field(#var, ctx)?;
                            }
                        }
                    }
                    FieldCategory::Block => quote! { let #emitted_var = bodies.block()?; },
                    FieldCategory::CFG => quote! { let #emitted_var = bodies.cfg()?; },
                    FieldCategory::DiGraph => quote! { let #emitted_var = bodies.digraph()?; },
                    FieldCategory::UnGraph => quote! { let #emitted_var = bodies.ungraph()?; },
                    FieldCategory::Signature => {
                        // Signature<T> is a compile-time value, not an IR node.
                        // Clone it directly — the Output = T constraint on HasParser
                        // ensures the AST stores Signature<T> matching the struct field.
                        quote! {
                            let #emitted_var = #var.clone();
                        }
                    }
                    _ => quote! {
                        let #emitted_var = #crate_path::EmitIR::emit(#var, ctx)?;
                    },
                }
            })
            .collect();

        quote! {
            #(#emit_stmts)*
        }
    }
}
