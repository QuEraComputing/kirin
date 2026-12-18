use kirin_derive_toolkit::{
    codegen::SingleField,
    ir::{Data, Input, StandardLayout, fields::Wrapper},
};
use proc_macro2::TokenStream;
use quote::quote;

/// Generate `From`, `Wraps` and `TryProjectTo` impls for pure wrapper dialects.
///
/// - **Pure wrapper enum** (all variants have `#[wraps]`): generates one `From<InnerTy>`
///   impl on the enum for each wrapped type, with its `Wraps` impls (`kirin_ir::embed`), and
///   one `TryProjectTo<InnerTy>` impl on the enum for each variant. With `#[kirin(builders)]`,
///   the builder template emits the `From` and `Wraps` impls instead.
/// - **Wrapper struct** (struct with `#[wraps]`): same, for the single inner type.
/// - **Non-pure-wrapper enum or non-wrapper struct**: emits nothing — Into/Project algebra
///   is only derivable when the dialect is a transparent composition of sub-dialects.
pub(crate) fn generate_project(ir: &Input<StandardLayout>, crate_path: &syn::Path) -> TokenStream {
    let name = &ir.name;
    let builder = LiftProjectImplBuilder::new(name, &ir.generics, crate_path);
    // When `#[kirin(builders)]` is enabled, the builder template emits
    // `impl From<Inner> for Self` for each wrapper variant, with its `Wraps`
    // impls. Skip emitting them here to avoid coherence conflicts; otherwise
    // emit them ourselves.
    let emit_direct_from = ir.attrs.builder.is_none();

    match &ir.data {
        Data::Enum(data) => {
            // A pure wrapper variant delegates entirely to its inner type with no side fields.
            let all_pure_wrappers = data
                .variants
                .iter()
                .all(|v| v.wraps.is_some() && v.fields.is_empty());
            if !all_pure_wrappers {
                return TokenStream::new();
            }

            data.variants
                .iter()
                .enumerate()
                .map(|(index, variant)| {
                    let wrapper = variant.wraps.as_ref().unwrap();
                    let variant_name = &variant.name;
                    let inner_ty = &wrapper.ty;
                    let fields = wrapper.single_field(wrapper.store(quote!(from)));
                    let constructor = quote!(#name::#variant_name #fields);
                    let fields = wrapper.single_field(quote!(inner));
                    let pattern = quote!(#name::#variant_name #fields);
                    let projected = wrapper.project(quote!(inner));
                    // `From<L>`/`TryProjectTo<L>` for a bare type parameter `L`
                    // overlap with every sibling variant's impls, since `L` may
                    // be instantiated to that sibling's wrapped type. Skip
                    let direct =
                        if data.variants.len() > 1 && wrapper.wraps_bare_type_param(&ir.generics) {
                            TokenStream::new()
                        } else {
                            let wraps = if emit_direct_from {
                                wrapper.wraps_impls(name, &ir.generics, index, crate_path)
                            } else {
                                TokenStream::new()
                            };
                            let direct = builder.direct(
                                &constructor,
                                &pattern,
                                &projected,
                                inner_ty,
                                emit_direct_from,
                            );
                            quote! { #direct #wraps }
                        };
                    let bridge = wrapper
                        .lift_project_from
                        .iter()
                        .map(|from_ty| {
                            let project_inner = quote! {
                                let inner = match self {
                                    #pattern => inner,
                                    _ => return Err(#crate_path::ProjectError::InvalidVariant),
                                };
                            };
                            builder.bridge(
                                &quote! { #constructor },
                                &project_inner,
                                wrapper,
                                from_ty,
                            )
                        })
                        .collect::<TokenStream>();

                    quote! {
                        #direct
                        #bridge
                    }
                })
                .collect()
        }
        Data::Struct(data) => {
            let Some(wrapper) = &data.wraps else {
                return TokenStream::new();
            };
            if !data.fields.is_empty() {
                return TokenStream::new();
            }
            let inner_ty = &wrapper.ty;
            let (impl_generics, ty_generics, where_clause) = ir.generics.split_for_impl();

            let fields = wrapper.single_field(wrapper.store(quote!(from)));
            let lift_body = quote!(#name #fields);
            let fields = wrapper.single_field(quote!(inner));
            let destruct = quote!(#name #fields);
            let projected = wrapper.project(quote!(inner));
            let bridge = wrapper
                .lift_project_from
                .iter()
                .map(|from_ty| {
                    let project_inner = quote! {
                        let #destruct = self;
                    };
                    builder.bridge(&lift_body, &project_inner, wrapper, from_ty)
                })
                .collect::<TokenStream>();

            let from_impl = if emit_direct_from {
                let wraps = wrapper.wraps_impls(name, &ir.generics, 0, crate_path);
                quote! {
                    #[automatically_derived]
                    impl #impl_generics ::core::convert::From<#inner_ty> for #name #ty_generics
                    #where_clause
                    {
                        fn from(from: #inner_ty) -> Self {
                            #lift_body
                        }
                    }

                    #wraps
                }
            } else {
                quote! {}
            };

            quote! {
                #from_impl

                #[automatically_derived]
                impl #impl_generics #crate_path::TryProjectTo<#inner_ty> for #name #ty_generics
                #where_clause
                {
                    type Error = #crate_path::ProjectError;
                    fn try_project_to(self) -> ::core::result::Result<#inner_ty, Self::Error> {
                        let #destruct = self;
                        Ok(#projected)
                    }
                }

                #bridge
            }
        }
    }
}

pub(crate) fn generate_wrapper_enum_direct(
    input: &syn::DeriveInput,
    crate_path: &syn::Path,
) -> syn::Result<TokenStream> {
    let name = &input.ident;
    let builder = LiftProjectImplBuilder::new(name, &input.generics, crate_path);
    let syn::Data::Enum(data) = &input.data else {
        return Err(syn::Error::new_spanned(
            input,
            "derivation only supports enum inputs",
        ));
    };

    let impls = data
        .variants
        .iter()
        .enumerate()
        .map(|(index, variant)| {
            // Validates the shape; the wrapper view below unboxes like `#[wraps]`.
            SingleField::from_fields(&variant.fields)?;
            let field = variant.fields.iter().next().expect("one field");
            let wrapper = Wrapper::new(0, field);
            let variant_name = &variant.ident;
            let fields = wrapper.single_field(wrapper.store(quote!(from)));
            let lift_body = quote! { Self::#variant_name #fields };
            let fields = wrapper.single_field(quote!(inner));
            let project_pattern = quote! { Self::#variant_name #fields };
            let projected = wrapper.project(quote!(inner));
            let direct =
                builder.direct(&lift_body, &project_pattern, &projected, &wrapper.ty, true);
            let wraps = wrapper.wraps_impls(name, &input.generics, index, crate_path);
            Ok(quote! { #direct #wraps })
        })
        .collect::<syn::Result<Vec<_>>>()?;

    Ok(quote! {
        #(#impls)*
    })
}

struct LiftProjectImplBuilder<'a> {
    name: &'a syn::Ident,
    crate_path: &'a syn::Path,
    impl_generics: syn::ImplGenerics<'a>,
    ty_generics: syn::TypeGenerics<'a>,
    where_clause: Option<&'a syn::WhereClause>,
}

impl<'a> LiftProjectImplBuilder<'a> {
    fn new(name: &'a syn::Ident, generics: &'a syn::Generics, crate_path: &'a syn::Path) -> Self {
        let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
        Self {
            name,
            crate_path,
            impl_generics,
            ty_generics,
            where_clause,
        }
    }

    fn direct(
        &self,
        lift_body: &TokenStream,
        project_pattern: &TokenStream,
        projected: &TokenStream,
        inner_ty: &syn::Type,
        emit_from: bool,
    ) -> TokenStream {
        let name = self.name;
        let crate_path = self.crate_path;
        let impl_generics = &self.impl_generics;
        let ty_generics = &self.ty_generics;
        let where_clause = self.where_clause;

        let from_impl = if emit_from {
            quote! {
                #[automatically_derived]
                impl #impl_generics ::core::convert::From<#inner_ty> for #name #ty_generics
                #where_clause
                {
                    fn from(from: #inner_ty) -> Self {
                        #lift_body
                    }
                }
            }
        } else {
            quote! {}
        };

        quote! {
            #from_impl

            #[automatically_derived]
            impl #impl_generics #crate_path::TryProjectTo<#inner_ty> for #name #ty_generics
            #where_clause
            {
                type Error = #crate_path::ProjectError;
                fn try_project_to(self) -> ::core::result::Result<#inner_ty, Self::Error> {
                    match self {
                        #project_pattern => Ok(#projected),
                        _ => Err(#crate_path::ProjectError::InvalidVariant),
                    }
                }
            }
        }
    }

    fn bridge(
        &self,
        lift_body: &TokenStream,
        project_inner: &TokenStream,
        wrapper: &kirin_derive_toolkit::ir::fields::Wrapper,
        from_ty: &syn::Path,
    ) -> TokenStream {
        let projected = wrapper.project(quote!(inner));
        let inner_ty = &wrapper.ty;
        let name = self.name;
        let crate_path = self.crate_path;
        let impl_generics = &self.impl_generics;
        let ty_generics = &self.ty_generics;
        let where_clause = self.where_clause;

        quote! {
            #[automatically_derived]
            impl #impl_generics ::core::convert::From<#from_ty> for #name #ty_generics
            #where_clause
            {
                fn from(from: #from_ty) -> Self {
                    let from = <#inner_ty as ::core::convert::From<#from_ty>>::from(from);
                    #lift_body
                }
            }

            #[automatically_derived]
            impl #impl_generics #crate_path::TryProjectTo<#from_ty> for #name #ty_generics
            #where_clause
            {
                type Error = #crate_path::ProjectError;

                fn try_project_to(self) -> ::core::result::Result<#from_ty, Self::Error> {
                    #project_inner
                    <#inner_ty as #crate_path::TryProjectTo<#from_ty>>::try_project_to(#projected)
                        .map_err(|_| #crate_path::ProjectError::InvalidVariant)
                }
            }
        }
    }
}
