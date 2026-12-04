use kirin_derive_toolkit::ir::fields::{FieldCategory, FieldInfo};
use proc_macro2::TokenStream;
use quote::quote;

use crate::ChumskyLayout;
use crate::attribute::Attribute;

use super::GenerateEmitIR;

impl GenerateEmitIR {
    pub(super) fn generate_field_emit_calls(
        &self,
        ast_fields: &[&FieldInfo<ChumskyLayout>],
        field_vars: &[syn::Ident],
        generics: &syn::Generics,
        _is_tuple: bool,
    ) -> TokenStream {
        let crate_path = &self.config.crate_path;

        let emit_stmts: Vec<_> = ast_fields
            .iter()
            .zip(field_vars.iter())
            .map(|(field, var)| {
                let emitted_var =
                    syn::Ident::new(&format!("{}_ir", var), proc_macro2::Span::call_site());

                match field.category() {
                    FieldCategory::Value => {
                        let attribute = Attribute::of(field).expect("attribute field");
                        let needs_emit_ir =
                            attribute.with.is_some() || attribute.uses_generics(generics);

                        if needs_emit_ir {
                            quote! {
                                let #emitted_var = #crate_path::EmitIR::emit(#var, ctx)?;
                            }
                        } else {
                            quote! {
                                let #emitted_var = #var.clone();
                            }
                        }
                    }
                    FieldCategory::Block => quote! {
                        let #emitted_var = #var.value.emit_with(ctx, emit_language_output)?;
                    },
                    FieldCategory::CFG => quote! {
                        let #emitted_var = #var.emit_with(ctx, emit_language_output)?;
                    },
                    FieldCategory::DiGraph => quote! {
                        let #emitted_var = #var.emit_with(ctx, emit_language_output)?;
                    },
                    FieldCategory::UnGraph => quote! {
                        let #emitted_var = #var.emit_with(ctx, emit_language_output)?;
                    },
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
