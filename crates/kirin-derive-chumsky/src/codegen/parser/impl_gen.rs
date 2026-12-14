//! Trait implementation generation for HasParser and HasDialectParser.

use proc_macro2::TokenStream;
use quote::quote;

use crate::ChumskyLayout;
use kirin_derive_toolkit::codegen::GenericsBuilder;

use crate::codegen::Syntax;
use crate::codegen::init_where_clause;

impl Syntax<'_> {
    /// Generates the `HasParser` impl for the original type.
    pub(super) fn generate_has_parser_impl(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        ast_name: &syn::Ident,
        crate_path: &syn::Path,
    ) -> TokenStream {
        if let kirin_derive_toolkit::ir::Data::Struct(data) = &ir_input.data
            && let Some(wrapper) = &data.0.wraps
        {
            return self.generate_wrapper_struct_has_parser_impl(ir_input, wrapper, crate_path);
        }

        let original_name = &ir_input.name;

        let impl_generics = self.build_original_type_impl_generics(ir_input);
        let (impl_generics, _, impl_where_clause) = impl_generics.split_for_impl();

        let (_, ty_generics, where_clause) = ir_input.generics.split_for_impl();

        let lt_t: syn::Lifetime = syn::parse_quote!('t);
        let bounds = &self.bounds;
        let mut wc = init_where_clause(where_clause, impl_where_clause);
        wc.predicates.push(bounds.ir_type_has_parser(&lt_t));
        wc.predicates.extend(bounds.value_types_has_parser(&lt_t));
        wc.predicates
            .extend(bounds.wrappers_has_dialect_parser(&lt_t));

        let output = self
            .shape
            .reference(&ir_input.generics, ast_name, &quote!(Self));
        wc.predicates.push(syn::parse_quote!(Self:'t));
        quote! {
            #[automatically_derived]
            impl #impl_generics #crate_path::HasParser<'t> for #original_name #ty_generics
            #wc
            {
                type Output = #output;

                fn parser<I>() -> #crate_path::BoxedParser<'t, I, Self::Output>
                where
                    I: #crate_path::TokenInput<'t>,
                {
                    use #crate_path::chumsky::prelude::*;
                    #crate_path::chumsky::recursive::recursive(|language| {
                        <#original_name #ty_generics as #crate_path::HasDialectParser<
                            't,
                        >>::recursive_parser::<I, Self>(language)
                    }).boxed()
                }
            }
        }
    }

    fn generate_wrapper_struct_has_parser_impl(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        wrapper: &kirin_derive_toolkit::ir::fields::Wrapper,
        crate_path: &syn::Path,
    ) -> TokenStream {
        let original_name = &ir_input.name;
        let wrapped_ty = &wrapper.ty;

        let impl_generics = self.build_original_type_impl_generics(ir_input);
        let (impl_generics, _, impl_where_clause) = impl_generics.split_for_impl();
        let (_, ty_generics, where_clause) = ir_input.generics.split_for_impl();

        let mut wc = init_where_clause(where_clause, impl_where_clause);
        wc.predicates
            .push(syn::parse_quote! {  #wrapped_ty: #crate_path::HasDialectParser<'t> });

        wc.predicates.push(syn::parse_quote!(Self:'t));
        quote! {
            #[automatically_derived]
            impl #impl_generics #crate_path::HasParser<'t> for #original_name #ty_generics #wc {
                type Output=<#wrapped_ty as #crate_path::HasDialectParser<'t>>::Output<Self>;
                fn parser<I:#crate_path::TokenInput<'t>>() -> #crate_path::BoxedParser<'t,I,Self::Output>{
                    use #crate_path::chumsky::prelude::*;
                    recursive(<Self as #crate_path::HasDialectParser<'t>>::recursive_parser::<I,Self>).boxed()
                }
            }
        }
    }

    pub(super) fn generate_dialect_parser_impl(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        ast_name: &syn::Ident,
        crate_path: &syn::Path,
    ) -> TokenStream {
        if let kirin_derive_toolkit::ir::Data::Struct(data) = &ir_input.data
            && let Some(wrapper) = &data.0.wraps
        {
            return self.generate_wrapper_struct_dialect_parser_impl(ir_input, wrapper, crate_path);
        }

        let original_name = &ir_input.name;

        let impl_generics = self.build_original_type_impl_generics(ir_input);
        let (impl_generics, _, impl_where_clause) = impl_generics.split_for_impl();

        let (_, ty_generics, where_clause) = ir_input.generics.split_for_impl();

        let lt_t: syn::Lifetime = syn::parse_quote!('t);
        let bounds = &self.bounds;
        let mut wc = init_where_clause(where_clause, impl_where_clause);
        wc.predicates.push(bounds.ir_type_has_parser(&lt_t));
        wc.predicates.extend(bounds.value_types_has_parser(&lt_t));
        wc.predicates
            .extend(bounds.wrappers_has_dialect_parser(&lt_t));

        let parser_body = self.generate_dialect_parser_body(ir_input, ast_name, crate_path);
        let ast_type = self
            .shape
            .reference(&ir_input.generics, ast_name, &quote!(__Language));

        quote! {
            #[automatically_derived]
            impl #impl_generics #crate_path::HasDialectParser<'t>
                for #original_name #ty_generics
            #wc
            {
                type Output<__Language> = #ast_type
                where
                    __Language: #crate_path::HasParser<'t> + 't;

                #[inline]
                fn namespaced_parser<I, __Language>(
                    language: #crate_path::RecursiveParser<'t, I, <__Language as #crate_path::HasParser<'t>>::Output>,
                    namespace: &[&'static str],
                ) -> #crate_path::BoxedParser<'t, I, Self::Output<__Language>>
                where
                    I: #crate_path::TokenInput<'t>,
                    __Language: #crate_path::HasParser<'t> + 't,
                    <__Language as #crate_path::HasParser<'t>>::Output: 't,
                {
                    use #crate_path::chumsky::prelude::*;
                    #parser_body.boxed()
                }
            }
        }
    }

    /// Builds impl generics for the original type's HasDialectParser impl.
    pub(super) fn build_original_type_impl_generics(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
    ) -> syn::Generics {
        GenericsBuilder::new(&self.ir_path).with_lifetimes(&ir_input.generics)
    }

    fn generate_wrapper_struct_dialect_parser_impl(
        &self,
        ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        wrapper: &kirin_derive_toolkit::ir::fields::Wrapper,
        crate_path: &syn::Path,
    ) -> TokenStream {
        let original_name = &ir_input.name;
        let wrapped_ty = &wrapper.ty;

        let impl_generics = self.build_original_type_impl_generics(ir_input);
        let (impl_generics, _, impl_where_clause) = impl_generics.split_for_impl();
        let (_, ty_generics, where_clause) = ir_input.generics.split_for_impl();

        let mut wc = init_where_clause(where_clause, impl_where_clause);
        wc.predicates
            .push(syn::parse_quote! { #wrapped_ty: #crate_path::HasDialectParser<'t> });

        quote! {
            #[automatically_derived]
            impl #impl_generics #crate_path::HasDialectParser<'t>
                for #original_name #ty_generics
            #wc
            {
                type Output<__Language> =
                    <#wrapped_ty as #crate_path::HasDialectParser<'t>>::Output<__Language>
                where
                    __Language: #crate_path::HasParser<'t> + 't;

                #[inline]
                fn namespaced_parser<I, __Language>(
                    language: #crate_path::RecursiveParser<'t, I, <__Language as #crate_path::HasParser<'t>>::Output>,
                    namespace: &[&'static str],
                ) -> #crate_path::BoxedParser<'t, I, Self::Output<__Language>>
                where
                    I: #crate_path::TokenInput<'t>,
                    __Language: #crate_path::HasParser<'t> + 't,
                    <__Language as #crate_path::HasParser<'t>>::Output: 't,
                {
                    <#wrapped_ty as #crate_path::HasDialectParser<'t>>::namespaced_parser::<I, __Language>(language, namespace)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use kirin_derive_toolkit::codegen::GenericsBuilder;
    use quote::quote;

    fn format_generics(generics: &syn::Generics) -> String {
        let tokens = quote! { #generics };
        tokens.to_string()
    }

    #[test]
    fn test_with_lifetimes_empty() {
        let ir_path: syn::Path = syn::parse_quote!(::kirin::ir);
        let builder = GenericsBuilder::new(&ir_path);

        let base = syn::Generics::default();
        let result = builder.with_lifetimes(&base);

        insta::assert_snapshot!("with_lifetimes_empty", format_generics(&result));
    }

    #[test]
    fn test_with_lifetimes_existing_type_param() {
        let ir_path: syn::Path = syn::parse_quote!(::kirin::ir);
        let builder = GenericsBuilder::new(&ir_path);

        let base: syn::Generics = syn::parse_quote!(<T: Clone>);
        let result = builder.with_lifetimes(&base);

        insta::assert_snapshot!("with_lifetimes_existing_type", format_generics(&result));
    }

    #[test]
    fn test_with_language_empty() {
        let ir_path: syn::Path = syn::parse_quote!(::kirin::ir);
        let builder = GenericsBuilder::new(&ir_path);

        let base = syn::Generics::default();
        let result = builder.with_language(&base);

        insta::assert_snapshot!("with_language_empty", format_generics(&result));
    }

    #[test]
    fn test_with_language_custom_ir_path() {
        let ir_path: syn::Path = syn::parse_quote!(my_kirin);
        let builder = GenericsBuilder::new(&ir_path);

        let base = syn::Generics::default();
        let result = builder.with_language(&base);

        insta::assert_snapshot!("with_language_custom_ir", format_generics(&result));
    }

    #[test]
    fn test_with_language_existing_type_param() {
        let ir_path: syn::Path = syn::parse_quote!(::kirin::ir);
        let builder = GenericsBuilder::new(&ir_path);

        let base: syn::Generics = syn::parse_quote!(<T: CompileTimeValue>);
        let result = builder.with_language(&base);

        insta::assert_snapshot!("with_language_existing_type", format_generics(&result));
    }
}
