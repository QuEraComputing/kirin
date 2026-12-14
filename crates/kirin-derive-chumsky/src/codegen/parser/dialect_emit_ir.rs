//! Code generation for the `HasDialectEmitIR` trait implementation.

use proc_macro2::TokenStream;
use quote::quote;

use crate::ChumskyLayout;
use crate::codegen::init_where_clause;

use crate::codegen::Syntax;

impl Syntax<'_> {
    /// Generates the `HasDialectEmitIR` impl for the original dialect type.
    /// A wrapper struct delegates to the wrapped dialect; any other dialect
    /// emits its own AST.
    pub(super) fn generate_has_dialect_emit_ir_impl(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        crate_path: &syn::Path,
    ) -> TokenStream {
        let original_name = &ir_input.name;
        let ir_path = &self.ir_path;

        let mut impl_generics = self.build_original_type_impl_generics(ir_input);
        impl_generics.params.push(syn::parse_quote! { __Language });
        let (impl_g, _, impl_where_clause) = impl_generics.split_for_impl();
        let (_, ty_generics, where_clause) = ir_input.generics.split_for_impl();

        let mut wc = init_where_clause(where_clause, impl_where_clause);
        let (open_body, emit_output) = if let kirin_derive_toolkit::ir::Data::Struct(data) =
            &ir_input.data
            && let Some(wrapper) = &data.0.wraps
        {
            let wrapped_ty = &wrapper.ty;
            wc.predicates.push(
                syn::parse_quote! { #wrapped_ty: #crate_path::HasDialectEmitIR<'t, __Language> + 't },
            );
            wc.predicates
                .push(syn::parse_quote! { __Language: #ir_path::Dialect });
            let wrapped = quote! { <#wrapped_ty as #crate_path::HasDialectEmitIR<'t, __Language>> };
            (
                quote! { #wrapped::open_body(output, index, ctx) },
                quote! { #wrapped::emit_output(output, ctx, bodies).map(Into::into) },
            )
        } else {
            let ir_type = &ir_input.attrs.ir_type;
            wc.predicates
                .push(syn::parse_quote! { __Language: #ir_path::Dialect<Type = #ir_type> });
            wc.predicates.extend(
                self.bounds
                    .emission(&syn::parse_quote!('t), &quote! { __Language }),
            );
            (
                quote! { output.open_body(index, ctx) },
                quote! { output.emit_with(ctx, bodies) },
            )
        };

        quote! {
            #[automatically_derived]
            impl #impl_g #crate_path::HasDialectEmitIR<'t, __Language>
                for #original_name #ty_generics
            #wc
            {
                #[inline]
                fn open_body(
                    output: &<Self as #crate_path::HasDialectParser<'t>>::Output,
                    index: usize,
                    ctx: &mut #crate_path::EmitContext<'_, __Language>,
                ) -> ::core::result::Result<
                    ::core::option::Option<#crate_path::OpenBody<__Language>>,
                    #crate_path::EmitError,
                > {
                    #open_body
                }

                #[inline]
                fn emit_output(
                    output: &<Self as #crate_path::HasDialectParser<'t>>::Output,
                    ctx: &mut #crate_path::EmitContext<'_, __Language>,
                    bodies: &mut #crate_path::Bodies,
                ) -> ::core::result::Result<Self, #crate_path::EmitError> {
                    #emit_output
                }
            }
        }
    }
}
