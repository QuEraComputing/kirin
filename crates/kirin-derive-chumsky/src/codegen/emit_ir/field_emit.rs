use kirin_derive_toolkit::ir::fields::{Collection, FieldCategory, FieldInfo, StorageShape};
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

        // Check fixed arities before creating any SSA bindings in the stage.
        let arity_checks = ast_fields
            .iter()
            .zip(field_vars)
            .filter_map(|(field, var)| {
                let Collection::Storage(storage) = &field.collection else {
                    return None;
                };
                let n = storage.fixed_len()?;
                let label = field.to_string();
                Some(quote! {
                    if #var.len() != #n {
                        return Err(#crate_path::EmitError::Custom(::std::format!(
                            "{} expects {} values, got {}", #label, #n, #var.len()
                        )));
                    }
                })
            });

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

                if let Collection::Storage(storage) = &field.collection {
                    let ty = &storage.ty;
                    let label = field.to_string();
                    // SmallVec::from_vec can retain a heap allocation based on
                    // the temporary capacity even when all elements fit inline.
                    if matches!(storage.shape, StorageShape::Inline) {
                        return quote! {
                            let #emitted_var: #ty = #crate_path::EmitIR::emit(#var, ctx)?
                                .into_iter().collect();
                        };
                    }
                    let convert = match &storage.shape {
                        StorageShape::BoxedSingle => quote!(<[_; 1]>::try_from(__values).map(|[v]| ::std::boxed::Box::new(v))),
                        StorageShape::BoxedArray(_) => quote!(::core::convert::TryInto::try_into(__values).map(::std::boxed::Box::new)),
                        StorageShape::BoxedCustom(inner) => quote!(<#inner as ::core::convert::TryFrom<_>>::try_from(__values).map(::std::boxed::Box::new)),
                        _ => quote!(<#ty as ::core::convert::TryFrom<_>>::try_from(__values)),
                    };
                    return quote! {
                        let #emitted_var: #ty = {
                            let __values = #crate_path::EmitIR::emit(#var, ctx)?;
                            #convert.map_err(|_| #crate_path::EmitError::Custom(
                                ::std::format!("{} rejected {} values", #label, #var.len())
                            ))?
                        };
                    };
                }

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
            #(#arity_checks)*
            #(#emit_stmts)*
        }
    }
}
