use crate::context::DeriveContext;
use crate::ir::{self, StandardLayout};
use crate::misc::{from_str, iter_infix};
use crate::tokens::{EnumDef, EnumVariant, StructDef, StructField};
use proc_macro2::TokenStream;
use quote::{ToTokens, format_ident, quote};

use super::Template;
use super::method_pattern::field_collection::{FieldCollection, FieldIterKind};
use super::trait_impl::FieldIterConfig;

/// A composite template set for field iterator traits.
///
/// Generates three pieces:
/// 1. Trait impl (e.g., `impl HasArguments for Type`)
/// 2. Iterator struct/enum definition
/// 3. `Iterator` impl for the generated iterator type
pub struct FieldIterTemplateSet {
    collection: FieldCollection,
    iter_name_suffix: syn::Ident,
}

impl FieldIterTemplateSet {
    pub fn new(config: FieldIterConfig, default_crate_path: &str, trait_lifetime: &str) -> Self {
        let trait_method: syn::Ident = from_str(config.trait_method);
        let iter_name_suffix =
            format_ident!("{}Iter", iter_infix(config.trait_name, config.trait_method));

        Self {
            collection: FieldCollection {
                field_kind: config.kind,
                mutable: config.mutable,
                default_crate_path: from_str(default_crate_path),
                trait_path: from_str(config.trait_name),
                trait_lifetime: from_str(trait_lifetime),
                trait_method,
                trait_type_iter: from_str(config.trait_type_iter),
                matching_type: from_str(config.matching_type),
            },
            iter_name_suffix,
        }
    }

    fn iter_type_name(&self, ctx: &DeriveContext<'_, StandardLayout>) -> syn::Ident {
        format_ident!("{}{}", ctx.meta.name, self.iter_name_suffix)
    }

    fn trait_generics(&self) -> syn::Generics {
        self.collection.trait_generics()
    }

    fn add_trait_lifetime(&self, generics: &syn::Generics) -> syn::Generics {
        let mut generics = generics.clone();
        let lifetime_ident = &self.collection.trait_lifetime.ident;
        let has_lifetime = generics
            .lifetimes()
            .any(|lt| lt.lifetime.ident == *lifetime_ident);
        if !has_lifetime {
            generics.params.insert(
                0,
                syn::GenericParam::Lifetime(syn::LifetimeParam::new(
                    self.collection.trait_lifetime.clone(),
                )),
            );
        }
        generics
    }

    fn iter_generics(
        &self,
        ctx: &DeriveContext<'_, StandardLayout>,
        needs_input_generics: bool,
    ) -> syn::Generics {
        if needs_input_generics {
            self.add_trait_lifetime(&ctx.meta.generics)
        } else {
            self.trait_generics()
        }
    }

    // Operand walks cross crate boundaries at both iterator construction and
    // next(). Let LLVM see through the language and dialect wrappers together.
    fn inline_arguments(&self) -> Option<TokenStream> {
        (matches!(self.collection.field_kind, FieldIterKind::Arguments) && !self.collection.mutable)
            .then(|| quote!(#[inline]))
    }

    fn trait_impl(
        &self,
        ctx: &DeriveContext<'_, StandardLayout>,
        iter_type: TokenStream,
        body: TokenStream,
    ) -> TokenStream {
        let generics = self.add_trait_lifetime(&ctx.meta.generics);
        let (impl_generics, _, where_clause) = generics.split_for_impl();
        let (_, type_generics, _) = ctx.meta.generics.split_for_impl();
        let input = &ctx.meta.name;
        let path = self.collection.full_trait_path(ctx);
        let lifetime = &self.collection.trait_lifetime;
        let method = &self.collection.trait_method;
        let assoc = &self.collection.trait_type_iter;
        let mutable = self.collection.mutable.then(|| quote!(mut));
        let inline = self.inline_arguments();
        quote! {
            #[automatically_derived]
            impl #impl_generics #path<#lifetime> for #input #type_generics #where_clause {
                type #assoc = #iter_type;
                #inline
                fn #method(&#lifetime #mutable self) -> Self::#assoc { #body }
            }
        }
    }

    // Full consumers such as for_each can dispatch once per iterator. Forward
    // its *current* state so a preceding next() or nth() stays consumed.
    fn argument_fold(
        &self,
        generics: &syn::Generics,
        body: impl FnOnce() -> TokenStream,
    ) -> Option<TokenStream> {
        let inline = self.inline_arguments()?;
        // Wrapped dialects can carry the user's generic parameters into the iterator.
        let fresh = |name: &str| {
            let mut id = format_ident!("{name}");
            while generics.type_params().any(|p| p.ident == id)
                || generics.const_params().any(|p| p.ident == id)
            {
                id = format_ident!("{id}_");
            }
            id
        };
        let acc = fresh("__KirinAcc");
        let fold = fresh("__KirinFold");
        let body = body();
        Some(quote! {
            #inline
            fn fold<#acc, #fold>(self, init: #acc, f: #fold) -> #acc
            where
                #fold: ::core::ops::FnMut(#acc, Self::Item) -> #acc,
            {
                #body
            }
        })
    }

    fn emit_struct(
        &self,
        ctx: &DeriveContext<'_, StandardLayout>,
        data: &ir::DataStruct<StandardLayout>,
    ) -> darling::Result<Vec<TokenStream>> {
        let stmt_ctx = ctx
            .statements
            .get(&data.0.name.to_string())
            .ok_or_else(|| darling::Error::custom("missing statement context"))?;

        let iter_name = self.iter_type_name(ctx);
        let matching_item = self.collection.matching_item(ctx);
        let iter_generics = self.iter_generics(ctx, stmt_ctx.is_wrapper);
        let iter_generics_tokens = iter_generics.clone();
        let (iter_impl_generics, iter_ty_generics, iter_where_clause) =
            iter_generics.split_for_impl();

        let (iter_expr, inner_type) = self.collection.statement_iter(ctx, stmt_ctx);
        let pattern = &stmt_ctx.pattern;
        let body = if stmt_ctx.pattern.is_empty() {
            quote! {
                #iter_name {
                    inner: #iter_expr,
                }
            }
        } else {
            quote! {
                let Self #pattern = self;
                #iter_name {
                    inner: #iter_expr,
                }
            }
        };

        let trait_impl = self.trait_impl(ctx, quote!(#iter_name #iter_ty_generics), body);

        let iter_def = StructDef {
            vis: quote! { pub },
            name: iter_name.clone(),
            generics: quote! { #iter_generics_tokens },
            fields: vec![StructField {
                vis: TokenStream::new(),
                name: syn::Ident::new("inner", proc_macro2::Span::call_site()),
                ty: inner_type,
            }],
        };

        // `nth` is forwarded so it skips through the inner iterator instead
        // of calling `next` once per element.
        let inline = self.inline_arguments();
        let fold = self.argument_fold(&iter_generics, || {
            quote!(::core::iter::Iterator::fold(self.inner, init, f))
        });
        let iter_impl_tokens = {
            let item = &matching_item;
            quote! {
                #[automatically_derived]
                impl #iter_impl_generics Iterator for #iter_name #iter_ty_generics #iter_where_clause {
                    type Item = #item;
                    #inline
                    fn next(&mut self) -> Option<Self::Item> {
                        self.inner.next()
                    }
                    #fold
                    fn nth(&mut self, n: usize) -> Option<Self::Item> {
                        self.inner.nth(n)
                    }
                }
            }
        };

        Ok(vec![
            trait_impl,
            iter_def.to_token_stream(),
            iter_impl_tokens,
        ])
    }

    fn emit_enum(
        &self,
        ctx: &DeriveContext<'_, StandardLayout>,
        data: &ir::DataEnum<StandardLayout>,
    ) -> darling::Result<Vec<TokenStream>> {
        let iter_name = self.iter_type_name(ctx);
        let matching_item = self.collection.matching_item(ctx);
        let needs_input_generics = data.variants.iter().any(|v| v.wraps.is_some());
        let iter_generics = self.iter_generics(ctx, needs_input_generics);
        let iter_generics_tokens = iter_generics.clone();
        let (iter_impl_generics, iter_ty_generics, iter_where_clause) =
            iter_generics.split_for_impl();

        let mut variant_idents = Vec::new();
        let mut variant_defs = Vec::new();
        let mut variant_exprs = Vec::new();

        for variant in &data.variants {
            let stmt_ctx = ctx
                .statements
                .get(&variant.name.to_string())
                .ok_or_else(|| {
                    darling::Error::custom(format!(
                        "missing statement context for '{}'",
                        variant.name
                    ))
                })?;

            let (iter_expr, inner_type) = self.collection.statement_iter(ctx, stmt_ctx);
            let variant_ident = &stmt_ctx.stmt.name;
            variant_idents.push(variant_ident.clone());

            variant_defs.push(EnumVariant {
                name: variant_ident.clone(),
                fields: vec![inner_type],
            });

            let pattern = &stmt_ctx.pattern;
            if stmt_ctx.pattern.is_empty() {
                variant_exprs.push(
                    quote! { Self::#variant_ident => #iter_name::#variant_ident(#iter_expr) },
                );
            } else {
                variant_exprs.push(
                    quote! { Self::#variant_ident #pattern => #iter_name::#variant_ident(#iter_expr) },
                );
            }
        }

        let body = if data.has_hidden_variants {
            quote! {
                match self {
                    #(#variant_exprs,)*
                    _ => unreachable!()
                }
            }
        } else {
            quote! {
                match self {
                    #(#variant_exprs),*
                }
            }
        };

        let trait_impl = self.trait_impl(ctx, quote!(#iter_name #iter_ty_generics), body);

        let iter_def = EnumDef {
            vis: quote! { pub },
            name: iter_name.clone(),
            generics: quote! { #iter_generics_tokens },
            variants: variant_defs,
        };

        // `nth` is forwarded so it skips through the inner iterators instead
        // of calling `next` once per element.
        let inline = self.inline_arguments();
        let fold = self.argument_fold(&iter_generics, || quote! {
            match self {
                #(Self::#variant_idents(inner) => ::core::iter::Iterator::fold(inner, init, f),)*
            }
        });
        let iter_impl_tokens = {
            let item = &matching_item;
            quote! {
                #[automatically_derived]
                impl #iter_impl_generics Iterator for #iter_name #iter_ty_generics #iter_where_clause {
                    type Item = #item;
                    #inline
                    fn next(&mut self) -> Option<Self::Item> {
                        match self {
                            #(Self::#variant_idents(inner) => inner.next(),)*
                        }
                    }
                    #fold
                    fn nth(&mut self, n: usize) -> Option<Self::Item> {
                        match self {
                            #(Self::#variant_idents(inner) => inner.nth(n),)*
                        }
                    }
                }
            }
        };

        Ok(vec![
            trait_impl,
            iter_def.to_token_stream(),
            iter_impl_tokens,
        ])
    }
}

impl Template<StandardLayout> for FieldIterTemplateSet {
    fn emit(&self, ctx: &DeriveContext<'_, StandardLayout>) -> darling::Result<Vec<TokenStream>> {
        match &ctx.input.data {
            ir::Data::Struct(data) => self.emit_struct(ctx, data),
            ir::Data::Enum(data) => self.emit_enum(ctx, data),
        }
    }
}
