use kirin_derive_toolkit::ir::fields::Wrapper;
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use super::generate::{FieldNames, StatementEquivalenceCodegen, Stmt};

/// The generated `Kind` of one input.
pub(super) struct Kind {
    /// The kind type's definition and impls; empty for a `#[wraps]` struct,
    /// which uses the wrapped type's kind.
    pub(super) definition: TokenStream,
    /// The type `StatementEquivalence::Kind` is set to.
    pub(super) ty: TokenStream,
    /// The body of `StatementEquivalence::kind`.
    pub(super) body: TokenStream,
}

impl StatementEquivalenceCodegen<'_> {
    pub(super) fn kind(&self) -> Kind {
        let name = &self.input.name;
        let kind_name = format_ident!("{}Kind", name);
        let vis = self.vis;
        let doc = format!("The kind of a [`{name}`] statement.");
        let derives = quote! { #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)] };

        // A struct is a single kind of statement, unless it wraps another
        // type's.
        if let [stmt] = self.stmts.as_slice()
            && stmt.variant.is_none()
        {
            return match &stmt.definition.wraps {
                Some(wrapper) => {
                    let krate = &self.krate;
                    let ty = &wrapper.ty;
                    let FieldNames { member, ours, .. } =
                        FieldNames::new(wrapper.field.ident.as_ref(), wrapper.field.index);
                    let inner = wrapper.borrow(quote!(#ours));
                    Kind {
                        definition: TokenStream::new(),
                        ty: quote! { <#ty as #krate::StatementEquivalence>::Kind },
                        body: quote! {
                            let Self { #member: #ours, .. } = self;
                            <#ty as #krate::StatementEquivalence>::kind(#inner)
                        },
                    }
                }
                None => Kind {
                    definition: quote! {
                        #[doc = #doc]
                        #[automatically_derived]
                        #derives
                        #vis struct #kind_name;
                    },
                    ty: quote! { #kind_name },
                    body: quote! { #kind_name },
                },
            };
        }

        let arms = self
            .stmts
            .iter()
            .map(|stmt| self.kind_arm(stmt, &kind_name));
        let hidden = self
            .has_hidden_variants
            .then(|| quote! { _ => unreachable!(), });
        let body = quote! {
            match self {
                #(#arms,)*
                #hidden
            }
        };

        // Without wrapped kinds the kind enum needs none of the generics.
        let has_wrapper = self
            .stmts
            .iter()
            .any(|stmt| stmt.definition.wraps.is_some());
        if !has_wrapper {
            let variants = self.stmts.iter().map(|stmt| stmt.variant);
            return Kind {
                definition: quote! {
                    #[doc = #doc]
                    #[automatically_derived]
                    #derives
                    #vis enum #kind_name {
                        #(#variants,)*
                    }
                },
                ty: quote! { #kind_name },
                body,
            };
        }

        let (_, ty_generics, _) = self.input.generics.split_for_impl();
        Kind {
            definition: self.generic_kind(&kind_name, &doc),
            ty: quote! { #kind_name #ty_generics },
            body,
        }
    }

    /// The `kind` match arm for `stmt`.
    fn kind_arm(&self, stmt: &Stmt<'_>, kind_name: &syn::Ident) -> TokenStream {
        let path = stmt.path();
        let variant = stmt.variant;
        match &stmt.definition.wraps {
            Some(wrapper) => {
                let krate = &self.krate;
                let ty = &wrapper.ty;
                let FieldNames { member, ours, .. } =
                    FieldNames::new(wrapper.field.ident.as_ref(), wrapper.field.index);
                let inner = wrapper.borrow(quote!(#ours));
                quote! {
                    #path { #member: #ours, .. } => #kind_name::#variant(
                        <#ty as #krate::StatementEquivalence>::kind(#inner)
                    )
                }
            }
            None => quote! { #path { .. } => #kind_name::#variant },
        }
    }

    /// The kind enum of an enum with `#[wraps]` variants, with its trait
    /// impls.
    ///
    /// A wrapped kind is named through the wrapped type, which may use the
    /// input's generics, so the kind enum takes all of them. A hidden
    /// uninhabited variant keeps every generic used. The trait impls are
    /// written out rather than derived, as a derive would require each
    /// generic to implement the trait, e.g. `T: Copy`.
    fn generic_kind(&self, kind_name: &syn::Ident, doc: &str) -> TokenStream {
        let krate = &self.krate;
        let vis = self.vis;
        let generics = &self.input.generics;
        let (impl_generics, ty_generics, _) = generics.split_for_impl();
        let where_clause = self.where_clause(&self.wrapper_predicates());

        let variants = self.stmts.iter().map(|stmt| {
            let variant = stmt.variant;
            match &stmt.definition.wraps {
                Some(wrapper) => {
                    let ty = &wrapper.ty;
                    quote! { #variant(<#ty as #krate::StatementEquivalence>::Kind) }
                }
                None => quote! { #variant },
            }
        });
        let types = generics.type_params().map(|param| &param.ident);
        let lifetimes = generics.lifetimes().map(|param| &param.lifetime);
        let phantom = (generics.type_params().next().is_some()
            || generics.lifetimes().next().is_some())
        .then(|| {
            quote! {
                #[doc(hidden)]
                __Phantom(
                    ::core::convert::Infallible,
                    ::core::marker::PhantomData<fn() -> (#(#types,)* #(&#lifetimes (),)*)>,
                ),
            }
        });
        let never = phantom
            .is_some()
            .then(|| quote! { Self::__Phantom(never, _) => match *never {}, });

        let wrapped = self
            .stmts
            .iter()
            .filter(|stmt| stmt.definition.wraps.is_some());
        let unit = self
            .stmts
            .iter()
            .filter(|stmt| stmt.definition.wraps.is_none());
        let eq_wrapped = wrapped.clone().map(|stmt| stmt.variant);
        let eq_unit = unit.clone().map(|stmt| stmt.variant);
        // `_` catches two different kinds. With a single variant there are
        // none, and Rust would warn that `_` is unreachable.
        let variant_count = self.stmts.len() + usize::from(phantom.is_some());
        let eq_fallback = (variant_count > 1).then(|| quote! { _ => false, });
        // The hasher's type parameter: `__H`, with leading underscores added
        // until no type or const parameter of the input has the name.
        let mut hasher = format_ident!("__H");
        while generics.type_params().any(|param| param.ident == hasher)
            || generics.const_params().any(|param| param.ident == hasher)
        {
            hasher = format_ident!("_{}", hasher);
        }
        let hash_wrapped = wrapped.clone().map(|stmt| stmt.variant);
        let hash_unit = unit.clone().map(|stmt| stmt.variant);
        let debug_wrapped = wrapped.map(|stmt| {
            let variant = stmt.variant;
            let text = variant.map(ToString::to_string);
            quote! { Self::#variant(kind) => f.debug_tuple(#text).field(kind).finish() }
        });
        let embeds = self.kind_embeds(kind_name);
        let debug_unit = unit.map(|stmt| {
            let variant = stmt.variant;
            let text = variant.map(ToString::to_string);
            quote! { Self::#variant => f.write_str(#text) }
        });

        quote! {
            #[doc = #doc]
            #[automatically_derived]
            #vis enum #kind_name #impl_generics #where_clause {
                #(#variants,)*
                #phantom
            }

            #[automatically_derived]
            impl #impl_generics ::core::clone::Clone for #kind_name #ty_generics #where_clause {
                fn clone(&self) -> Self {
                    *self
                }
            }

            #[automatically_derived]
            impl #impl_generics ::core::marker::Copy for #kind_name #ty_generics #where_clause {}

            #[automatically_derived]
            impl #impl_generics ::core::cmp::PartialEq for #kind_name #ty_generics #where_clause {
                fn eq(&self, other: &Self) -> bool {
                    match (self, other) {
                        #((Self::#eq_wrapped(a), Self::#eq_wrapped(b)) => a == b,)*
                        #((Self::#eq_unit, Self::#eq_unit) => true,)*
                        #eq_fallback
                    }
                }
            }

            #[automatically_derived]
            impl #impl_generics ::core::cmp::Eq for #kind_name #ty_generics #where_clause {}

            #[automatically_derived]
            impl #impl_generics ::core::hash::Hash for #kind_name #ty_generics #where_clause {
                fn hash<#hasher: ::core::hash::Hasher>(&self, state: &mut #hasher) {
                    ::core::hash::Hash::hash(&::core::mem::discriminant(self), state);
                    match self {
                        #(Self::#hash_wrapped(kind) => ::core::hash::Hash::hash(kind, state),)*
                        #(Self::#hash_unit => {})*
                        #never
                    }
                }
            }

            #[automatically_derived]
            impl #impl_generics ::core::fmt::Debug for #kind_name #ty_generics #where_clause {
                fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                    match self {
                        #(#debug_wrapped,)*
                        #(#debug_unit,)*
                        #never
                    }
                }
            }

            #embeds
        }
    }

    /// For each `#[wraps]` variant, the impls putting the wrapped type's kind
    /// into the kind enum `kind_name`: `Embed` at `At`, and the `Wraps` impls
    /// through which kinds nested deeper embed.
    fn kind_embeds(&self, kind_name: &syn::Ident) -> TokenStream {
        let krate = &self.krate;
        let mut generics = self.input.generics.clone();
        generics.where_clause = self.where_clause(&self.wrapper_predicates());
        let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
        let holder = quote! { #kind_name #ty_generics };
        self.stmts
            .iter()
            .enumerate()
            .filter_map(|(index, stmt)| Some((index, stmt.variant, stmt.definition.wraps.as_ref()?)))
            .map(|(index, variant, wrapper)| {
                let ty = &wrapper.ty;
                let inner = quote! { <#ty as #krate::StatementEquivalence>::Kind };
                let build = quote! { Self::#variant };
                let routes = Wrapper::route_impls(&holder, &inner, &build, &generics, index, krate);
                // Not `From`: rustc cannot tell that the projected kind
                // differs from the kind enum, so `From<Inner::Kind>` would overlap
                // `impl<T> From<T> for T`. A bare type parameter's kind gets
                // no `Embed` impl: the orphan rule rejects `Embed` implemented
                // for `<L as StatementEquivalence>::Kind`.
                let embed = (!wrapper.wraps_bare_type_param(&self.input.generics)).then(|| {
                    quote! {
                        #[automatically_derived]
                        impl #impl_generics #krate::Embed<#holder, #krate::embed::At<#index>> for #inner #where_clause {
                            fn embed(self) -> #holder {
                                #kind_name::#variant(self)
                            }
                        }
                    }
                });
                quote! {
                    #embed
                    #routes
                }
            })
            .collect()
    }
}
