//! The impls generated for a type enum.

use proc_macro2::TokenStream;
use quote::quote;

use super::display::display_body;
use super::parser::parser_body;
use super::variant::{VariantFormat, split_variants, variant_formats};
use crate::ChumskyLayout;
use crate::PrettyPrintLayout;
use kirin_derive_toolkit::ir::{Data, Input, Layout};

/// Generates `Display`, `HasParser`, and `DirectlyParsable` impls for a type enum.
pub struct GenerateTypeEnum;

impl GenerateTypeEnum {
    /// Generates all impls for the `HasParser` derive on a type enum.
    pub fn generate(ir_input: &Input<ChumskyLayout>) -> TokenStream {
        let formats = variant_formats(ir_input).expect("is_type_enum verified the formats");
        let variants = split_variants(ir_input, &formats);
        if let Err(error) = variants.iter().try_for_each(VariantFormat::check_tokens) {
            return error.to_compile_error();
        }

        let display_impl = Self::generate_display(ir_input, &variants);
        let has_parser_impl = Self::generate_has_parser(ir_input, &variants);
        let directly_parsable_impl = Self::generate_directly_parsable(ir_input);

        quote! {
            #display_impl
            #has_parser_impl
            #directly_parsable_impl
        }
    }

    /// Generates the `PrettyPrintViaDisplay` marker impl for the `PrettyPrint` derive.
    pub fn generate_pretty_print_via_display(ir_input: &Input<PrettyPrintLayout>) -> TokenStream {
        let name = &ir_input.name;
        let formats = variant_formats(ir_input).expect("is_type_enum verified the formats");
        let variants = split_variants(ir_input, &formats);
        let (impl_generics, ty_generics, _) = ir_input.generics.split_for_impl();
        let where_clause = field_bounds(ir_input, &variants, |_| quote! { ::core::fmt::Display });

        let prettyless_path: syn::Path = ir_input
            .extra_attrs
            .crate_path
            .as_ref()
            .cloned()
            .unwrap_or_else(|| syn::parse_quote!(::kirin::pretty));

        quote! {
            #[automatically_derived]
            impl #impl_generics #prettyless_path::PrettyPrintViaDisplay
                for #name #ty_generics
            #where_clause
            {}
        }
    }

    fn generate_display(
        ir_input: &Input<ChumskyLayout>,
        variants: &[VariantFormat<'_>],
    ) -> TokenStream {
        let name = &ir_input.name;
        let (impl_generics, ty_generics, _) = ir_input.generics.split_for_impl();
        let mut where_clause =
            field_bounds(ir_input, variants, |_| quote! { ::core::fmt::Display });
        add_optional_field_bounds(&mut where_clause, variants, |ty| {
            quote! { #ty: ::core::default::Default + ::core::cmp::PartialEq }
        });
        let has_hidden_variants =
            matches!(&ir_input.data, Data::Enum(data) if data.has_hidden_variants);
        let body = display_body(name, variants, has_hidden_variants);

        quote! {
            #[automatically_derived]
            impl #impl_generics ::core::fmt::Display for #name #ty_generics
            #where_clause
            {
                fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                    #body
                }
            }
        }
    }

    fn generate_has_parser(
        ir_input: &Input<ChumskyLayout>,
        variants: &[VariantFormat<'_>],
    ) -> TokenStream {
        let name = &ir_input.name;
        let (_, ty_generics, _) = ir_input.generics.split_for_impl();
        let crate_path = ir_input.extra_crate_path(|| syn::parse_quote!(::kirin::parsers));
        let mut where_clause = field_bounds(
            ir_input,
            variants,
            |ty| quote! { #crate_path::HasParser<'t, Output = #ty> + 't },
        );
        add_optional_field_bounds(&mut where_clause, variants, |ty| {
            quote! { #ty: ::core::default::Default + ::core::cmp::PartialEq }
        });
        where_clause
            .get_or_insert_with(|| syn::parse_quote!(where))
            .predicates
            .push(syn::parse_quote! { Self: ::core::clone::Clone + ::core::cmp::PartialEq });

        // Build a label from the enum name in kebab-case
        let label = to_kebab_case(&name.to_string());
        let body = parser_body(name, variants, &crate_path, &label);

        // Add 't lifetime to impl generics
        let mut generics_with_lifetime = ir_input.generics.clone();
        let t_lt = syn::Lifetime::new("'t", proc_macro2::Span::call_site());
        if !generics_with_lifetime
            .params
            .iter()
            .any(|p| matches!(p, syn::GenericParam::Lifetime(l) if l.lifetime.ident == "t"))
        {
            generics_with_lifetime.params.insert(
                0,
                syn::GenericParam::Lifetime(syn::LifetimeParam::new(t_lt)),
            );
        }
        let (impl_generics, _, _) = generics_with_lifetime.split_for_impl();

        quote! {
            #[automatically_derived]
            impl #impl_generics #crate_path::HasParser<'t> for #name #ty_generics
            #where_clause
            {
                type Output = #name #ty_generics;

                fn parser<__I>() -> #crate_path::BoxedParser<'t, __I, Self::Output>
                where
                    __I: #crate_path::TokenInput<'t>,
                {
                    #body
                }
            }
        }
    }

    fn generate_directly_parsable(ir_input: &Input<ChumskyLayout>) -> TokenStream {
        let name = &ir_input.name;
        let (impl_generics, ty_generics, _) = ir_input.generics.split_for_impl();
        let mut where_clause = ir_input.generics.where_clause.clone();
        where_clause
            .get_or_insert_with(|| syn::parse_quote!(where))
            .predicates
            .push(syn::parse_quote! { Self: ::core::clone::Clone });

        let crate_path = ir_input.extra_crate_path(|| syn::parse_quote!(::kirin::parsers));

        quote! {
            #[automatically_derived]
            impl #impl_generics #crate_path::DirectlyParsable for #name #ty_generics
            #where_clause
            {}
        }
    }
}

/// Returns the input's where clause extended with `ty: bound(ty)` for every
/// distinct field type.
fn field_bounds<L: Layout>(
    ir_input: &Input<L>,
    variants: &[VariantFormat<'_>],
    bound: impl Fn(&syn::Type) -> TokenStream,
) -> Option<syn::WhereClause> {
    let mut where_clause = ir_input.generics.where_clause.clone();
    let mut seen: Vec<&syn::Type> = Vec::new();
    for field in variants.iter().flat_map(|variant| &variant.fields) {
        if seen.contains(&&field.ty) {
            continue;
        }
        seen.push(&field.ty);
        let ty = &field.ty;
        let bound = bound(ty);
        where_clause
            .get_or_insert_with(|| syn::parse_quote!(where))
            .predicates
            .push(syn::parse_quote! { #ty: #bound });
    }
    where_clause
}

/// Adds `Default + PartialEq` (or another bound) for fields inside trailing
/// optional sections.
fn add_optional_field_bounds(
    where_clause: &mut Option<syn::WhereClause>,
    variants: &[VariantFormat<'_>],
    bound: impl Fn(&syn::Type) -> TokenStream,
) {
    let mut seen: Vec<&syn::Type> = Vec::new();
    for variant in variants {
        for position in variant.optional_field_indices() {
            let ty = &variant.fields[position].ty;
            if seen.contains(&ty) {
                continue;
            }
            seen.push(ty);
            let predicate = bound(ty);
            where_clause
                .get_or_insert_with(|| syn::parse_quote!(where))
                .predicates
                .push(syn::parse_quote! { #predicate });
        }
    }
}

/// Converts a PascalCase name to kebab-case.
pub(super) fn to_kebab_case(s: &str) -> String {
    let mut result = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_uppercase() {
            if i > 0 {
                result.push('-');
            }
            result.push(ch.to_lowercase().next().unwrap());
        } else {
            result.push(ch);
        }
    }
    result
}
