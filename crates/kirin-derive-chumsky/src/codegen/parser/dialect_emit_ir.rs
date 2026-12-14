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
        let language_parser: syn::WherePredicate =
            syn::parse_quote! { __Language: #crate_path::HasParser<'t> + 't };
        let body = if let kirin_derive_toolkit::ir::Data::Struct(data) = &ir_input.data
            && let Some(wrapper) = &data.0.wraps
        {
            let wrapped_ty = &wrapper.ty;
            wc.predicates.push(
                syn::parse_quote! { #wrapped_ty: #crate_path::HasDialectEmitIR<'t, __Language> + 't },
            );
            wc.predicates
                .push(syn::parse_quote! { __Language: #ir_path::Dialect });
            wc.predicates.push(language_parser);
            quote! {
                <#wrapped_ty as #crate_path::HasDialectEmitIR<'t, __Language>>::emit_output(
                    output,
                    ctx,
                    emit_language_output,
                ).map(Into::into)
            }
        } else {
            let ir_type = &ir_input.attrs.ir_type;
            wc.predicates
                .push(syn::parse_quote! { __Language: #ir_path::Dialect<Type = #ir_type> });
            wc.predicates.push(language_parser);
            wc.predicates.extend(
                self.bounds
                    .emission(&syn::parse_quote!('t), &quote! { __Language }),
            );
            let callback = if self.shape.language {
                quote!(emit_language_output)
            } else {
                quote!(&|_, _| unreachable!())
            };
            quote! { output.emit_with(ctx, #callback) }
        };

        quote! {
            #[automatically_derived]
            impl #impl_g #crate_path::HasDialectEmitIR<'t, __Language>
                for #original_name #ty_generics
            #wc
            {
                #[inline]
                fn emit_output<__EmitLanguageOutput>(
                    output: &<Self as #crate_path::HasDialectParser<'t>>::Output<__Language>,
                    ctx: &mut #crate_path::EmitContext<'_, __Language>,
                    emit_language_output: &__EmitLanguageOutput,
                ) -> ::core::result::Result<Self, #crate_path::EmitError>
                where
                    __EmitLanguageOutput: for<'ctx> Fn(
                        &<__Language as #crate_path::HasParser<'t>>::Output,
                        &mut #crate_path::EmitContext<'ctx, __Language>,
                    ) -> ::core::result::Result<#ir_path::Statement, #crate_path::EmitError>,
                {
                    #body
                }
            }
        }
    }
}
