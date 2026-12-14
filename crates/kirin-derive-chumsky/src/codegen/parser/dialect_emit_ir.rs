//! Code generation for the `HasDialectEmitIR` trait implementation.

use proc_macro2::TokenStream;
use quote::quote;

use crate::ChumskyLayout;
use crate::codegen::init_where_clause;

use crate::codegen::Syntax;

/// Inserts the token lifetime and enclosing language into
/// a clone of the input's generics for `HasDialectEmitIR` impls.
fn build_dialect_emit_ir_generics(
    ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
) -> syn::Generics {
    let mut generics = ir_input.generics.clone();
    let tokens_lt = syn::Lifetime::new("'tokens", proc_macro2::Span::call_site());
    if !generics
        .params
        .iter()
        .any(|p| matches!(p, syn::GenericParam::Lifetime(l) if l.lifetime.ident == "tokens"))
    {
        generics.params.insert(
            0,
            syn::GenericParam::Lifetime(syn::LifetimeParam::new(tokens_lt)),
        );
    }
    generics.params.push(syn::parse_quote! { __Language });
    generics
}

impl Syntax<'_> {
    /// Generates the `HasDialectEmitIR` impl for the original dialect type.
    pub(super) fn generate_has_dialect_emit_ir_impl(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        crate_path: &syn::Path,
    ) -> TokenStream {
        if let kirin_derive_toolkit::ir::Data::Struct(data) = &ir_input.data
            && let Some(wrapper) = &data.0.wraps
        {
            return self
                .generate_wrapper_struct_dialect_emit_ir_impl(ir_input, wrapper, crate_path);
        }

        self.generate_regular_dialect_emit_ir_impl(ir_input, crate_path)
    }

    fn generate_regular_dialect_emit_ir_impl(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        crate_path: &syn::Path,
    ) -> TokenStream {
        let original_name = &ir_input.name;
        let ir_path = &self.ir_path;
        let ir_type = &ir_input.attrs.ir_type;

        let impl_generics = build_dialect_emit_ir_generics(ir_input);
        let (impl_g, _, impl_where_clause) = impl_generics.split_for_impl();
        let (_, ty_generics, where_clause) = ir_input.generics.split_for_impl();

        let callback = if self.shape.language {
            quote!(emit_language_output)
        } else {
            quote!(&|_, _| unreachable!())
        };
        let lt_tokens: syn::Lifetime = syn::parse_quote!('tokens);
        let lang = quote! { __Language };
        let bounds = &self.bounds;

        let mut wc = init_where_clause(where_clause, impl_where_clause);
        wc.predicates
            .push(syn::parse_quote! { __Language: #ir_path::Dialect<Type = #ir_type> });
        wc.predicates
            .push(syn::parse_quote! { __Language: #crate_path::HasParser<'tokens> + 'tokens });
        wc.predicates.extend(bounds.emission(&lt_tokens, &lang));

        quote! {
            #[automatically_derived]
            impl #impl_g #crate_path::HasDialectEmitIR<'tokens, __Language>
                for #original_name #ty_generics
            #wc
            {
                #[inline]
                fn emit_output<__EmitLanguageOutput>(
                    output: &<Self as #crate_path::HasDialectParser<'tokens>>::Output<__Language>,
                    ctx: &mut #crate_path::EmitContext<'_, __Language>,
                    emit_language_output: &__EmitLanguageOutput,
                ) -> ::core::result::Result<Self, #crate_path::EmitError>
                where
                    __EmitLanguageOutput: for<'ctx> Fn(
                        &<__Language as #crate_path::HasParser<'tokens>>::Output,
                        &mut #crate_path::EmitContext<'ctx, __Language>,
                    ) -> ::core::result::Result<#ir_path::Statement, #crate_path::EmitError>,
                {
                    output.emit_with(ctx, #callback)
                }
            }
        }
    }

    fn generate_wrapper_struct_dialect_emit_ir_impl(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        wrapper: &kirin_derive_toolkit::ir::fields::Wrapper,
        crate_path: &syn::Path,
    ) -> TokenStream {
        let original_name = &ir_input.name;
        let wrapped_ty = &wrapper.ty;
        let ir_path = &self.ir_path;

        let impl_generics = build_dialect_emit_ir_generics(ir_input);
        let (impl_g, _, impl_where_clause) = impl_generics.split_for_impl();
        let (_, ty_generics, where_clause) = ir_input.generics.split_for_impl();

        let mut wc = init_where_clause(where_clause, impl_where_clause);
        wc.predicates.push(
            syn::parse_quote! { #wrapped_ty: #crate_path::HasDialectEmitIR<'tokens, __Language> },
        );
        wc.predicates
            .push(syn::parse_quote! { __Language: #ir_path::Dialect });
        wc.predicates
            .push(syn::parse_quote! { __Language: #crate_path::HasParser<'tokens> + 'tokens });

        quote! {
            #[automatically_derived]
            impl #impl_g #crate_path::HasDialectEmitIR<'tokens, __Language>
                for #original_name #ty_generics
            #wc
            {
                #[inline]
                fn emit_output<__EmitLanguageOutput>(
                    output: &<Self as #crate_path::HasDialectParser<'tokens>>::Output<__Language>,
                    ctx: &mut #crate_path::EmitContext<'_, __Language>,
                    emit_language_output: &__EmitLanguageOutput,
                ) -> ::core::result::Result<Self, #crate_path::EmitError>
                where
                    __EmitLanguageOutput: for<'ctx> Fn(
                        &<__Language as #crate_path::HasParser<'tokens>>::Output,
                        &mut #crate_path::EmitContext<'ctx, __Language>,
                    ) -> ::core::result::Result<#ir_path::Statement, #crate_path::EmitError>,
                {
                    <#wrapped_ty as #crate_path::HasDialectEmitIR<'tokens, __Language>>::emit_output(
                        output,
                        ctx,
                        emit_language_output,
                    ).map(Into::into)
                }
            }
        }
    }
}
