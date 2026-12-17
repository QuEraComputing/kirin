use crate::context::{DeriveContext, StatementContext};
use crate::ir::{self, StandardLayout, fields::Collection};
use crate::tokens::{DelegationAssocType, DelegationCall};
use proc_macro2::TokenStream;
use quote::{ToTokens, format_ident, quote};

use super::MethodPattern;

/// Field category to generate iterators for.
///
/// Each variant corresponds to a field classification on an IR statement
/// (e.g., `Arguments` collects fields tagged as operation arguments).
#[derive(Clone, Copy, Debug)]
pub enum FieldIterKind {
    /// Operand/argument fields.
    Arguments,
    /// Result fields.
    Results,
    /// Operand/argument fields, one `ValueField` per field rather than one
    /// item per value.
    ArgumentFields,
    /// Result fields, one `ValueField` per field rather than one item per
    /// value.
    ResultFields,
    /// Stage-local symbol attributes.
    Symbols,
    /// Block body fields.
    Blocks,
    /// Successor block references.
    Successors,
    /// Nested CFG fields.
    CFG,
    /// Directed graph body fields.
    Digraphs,
    /// Undirected graph body fields.
    Ungraphs,
}

/// Method pattern that chains field iterators for a given [`FieldIterKind`] category.
///
/// For wrapper (`#[wraps]`) variants, delegates to the wrapped type's trait method.
/// For non-wrapper variants, chains `.iter()` / `.iter_mut()` calls across all fields
/// of the matching category, producing a single composite iterator expression.
pub struct FieldCollection {
    /// Which field category to iterate over.
    pub field_kind: FieldIterKind,
    /// Whether to generate mutable iterators (`iter_mut` vs `iter`).
    pub mutable: bool,
    /// Default crate path prefix (e.g., `::kirin::ir`).
    pub default_crate_path: syn::Path,
    /// Trait path for delegation on wrapper variants.
    pub trait_path: syn::Path,
    /// Lifetime parameter on the iterator trait (e.g., `'a`).
    pub trait_lifetime: syn::Lifetime,
    /// Trait method name (e.g., `arguments`).
    pub trait_method: syn::Ident,
    /// Associated iterator type name on the trait (e.g., `ArgumentsIter`).
    pub trait_type_iter: syn::Ident,
    /// The element type that the iterator yields (e.g., `Value`).
    pub matching_type: syn::Path,
}

impl FieldCollection {
    /// Resolve the trait path, applying any `#[kirin(crate = ...)]` override.
    pub fn full_trait_path(&self, ctx: &DeriveContext<'_, StandardLayout>) -> syn::Path {
        ctx.meta
            .path_builder(&self.default_crate_path)
            .full_trait_path(&self.trait_path)
    }

    /// Resolve the element type path, applying any crate override.
    pub fn full_matching_type(&self, ctx: &DeriveContext<'_, StandardLayout>) -> syn::Path {
        ctx.meta
            .path_builder(&self.default_crate_path)
            .full_path(&self.matching_type)
    }

    /// Whether the iterator yields one `ValueField` per field instead of one
    /// item per value.
    fn grouped(&self) -> bool {
        matches!(
            self.field_kind,
            FieldIterKind::ArgumentFields | FieldIterKind::ResultFields
        )
    }

    /// The `ValueField` path, applying any crate override.
    fn value_field_path(&self, ctx: &DeriveContext<'_, StandardLayout>) -> syn::Path {
        ctx.meta
            .path_builder(&self.default_crate_path)
            .full_path(&syn::parse_quote!(ValueField))
    }

    /// Build the iterator `Item` type (e.g., `&'a Value`, `&'a mut Value`, or
    /// `ValueField<'a, Value>` for the grouped kinds).
    pub fn matching_item(&self, ctx: &DeriveContext<'_, StandardLayout>) -> TokenStream {
        let lifetime = &self.trait_lifetime;
        let matching_type = self.full_matching_type(ctx);
        if self.grouped() {
            let value_field = self.value_field_path(ctx);
            quote! { #value_field<#lifetime, #matching_type> }
        } else if self.mutable {
            quote! { &#lifetime mut #matching_type }
        } else {
            quote! { &#lifetime #matching_type }
        }
    }

    fn fields_for_kind(&self, statement: &ir::Statement<StandardLayout>) -> Vec<FieldAccess> {
        match self.field_kind {
            FieldIterKind::Arguments | FieldIterKind::ArgumentFields => statement
                .arguments()
                .map(FieldAccess::from_field_info)
                .collect(),
            FieldIterKind::Results | FieldIterKind::ResultFields => statement
                .results()
                .map(FieldAccess::from_field_info)
                .collect(),
            FieldIterKind::Symbols => statement
                .iter_all_fields()
                .filter(|field| field.category() == ir::fields::FieldCategory::Symbol)
                .map(FieldAccess::from_field_info)
                .collect(),
            FieldIterKind::Blocks => statement
                .blocks()
                .map(FieldAccess::from_field_info)
                .collect(),
            FieldIterKind::Successors => statement
                .successors()
                .map(FieldAccess::from_field_info)
                .collect(),
            FieldIterKind::CFG => statement.cfgs().map(FieldAccess::from_field_info).collect(),
            FieldIterKind::Digraphs => statement
                .digraphs()
                .map(FieldAccess::from_field_info)
                .collect(),
            FieldIterKind::Ungraphs => statement
                .ungraphs()
                .map(FieldAccess::from_field_info)
                .collect(),
        }
    }

    fn iter_expr(
        &self,
        ctx: &DeriveContext<'_, StandardLayout>,
        fields: &[FieldAccess],
        matching_item: &TokenStream,
    ) -> TokenStream {
        let ir_path = ctx
            .meta
            .path_builder(&self.default_crate_path)
            .full_crate_path();
        let value_field = self.grouped().then(|| self.value_field_path(ctx));
        let mut expr = None;
        for field in fields {
            let iter = match &value_field {
                Some(value_field) => field.group_expr(value_field, &ir_path),
                None => field.iter_expr(self.mutable, &ir_path),
            };
            expr = Some(match expr {
                Some(acc) => quote! { #acc.chain(#iter) },
                None => iter,
            });
        }
        expr.unwrap_or_else(|| quote! { std::iter::empty::<#matching_item>() })
    }

    /// Compute the concrete iterator type by chaining `Chain<...>` wrappers for each field.
    ///
    /// Returns `Empty<Item>` when `fields` is empty.
    pub fn iter_type(
        &self,
        ctx: &DeriveContext<'_, StandardLayout>,
        fields: &[FieldAccess],
        matching_item: &TokenStream,
    ) -> TokenStream {
        let matching_type = self.full_matching_type(ctx);
        let lifetime = &self.trait_lifetime;
        let mut ty = None;
        for field in fields {
            let next_ty = if self.grouped() {
                quote! { std::iter::Once<#matching_item> }
            } else {
                field.iter_type(self.mutable, lifetime, &matching_type, matching_item)
            };
            ty = Some(match ty {
                Some(acc) => quote! { std::iter::Chain<#acc, #next_ty> },
                None => next_ty,
            });
        }
        ty.unwrap_or_else(|| quote! { std::iter::Empty<#matching_item> })
    }

    /// Compute the iterator expression and inner type for a statement.
    pub fn statement_iter(
        &self,
        ctx: &DeriveContext<'_, StandardLayout>,
        stmt_ctx: &StatementContext<'_, StandardLayout>,
    ) -> (TokenStream, TokenStream) {
        let matching_item = self.matching_item(ctx);
        if stmt_ctx.is_wrapper {
            let wrapper_expr = self.wrapper_expr(ctx, stmt_ctx);
            let wrapper_type = self.wrapper_type(ctx, stmt_ctx);
            if matches!(self.field_kind, FieldIterKind::Symbols) {
                let fields = self.fields_for_kind(stmt_ctx.stmt);
                if !fields.is_empty() {
                    let iter_expr = self.iter_expr(ctx, &fields, &matching_item);
                    let iter_type = self.iter_type(ctx, &fields, &matching_item);
                    return (
                        quote! { #wrapper_expr.chain(#iter_expr) },
                        quote! { std::iter::Chain<#wrapper_type, #iter_type> },
                    );
                }
            }
            (wrapper_expr, wrapper_type)
        } else {
            let fields = self.fields_for_kind(stmt_ctx.stmt);
            let iter_expr = self.iter_expr(ctx, &fields, &matching_item);
            let inner_type = self.iter_type(ctx, &fields, &matching_item);
            (iter_expr, inner_type)
        }
    }

    fn wrapper_expr(
        &self,
        ctx: &DeriveContext<'_, StandardLayout>,
        stmt_ctx: &StatementContext<'_, StandardLayout>,
    ) -> TokenStream {
        let wrapper = stmt_ctx.wrapper.expect("wrapper expected");
        let wrapper_field = {
            let name = wrapper.field.name();
            quote! { #name }
        };
        let wrapper_ty = &wrapper.ty;
        let trait_path = self.full_trait_path(ctx);
        DelegationCall {
            wrapper_ty: quote! { #wrapper_ty },
            trait_path: quote! { #trait_path },
            trait_method: self.trait_method.clone(),
            field: wrapper_field,
        }
        .to_token_stream()
    }

    fn wrapper_type(
        &self,
        ctx: &DeriveContext<'_, StandardLayout>,
        stmt_ctx: &StatementContext<'_, StandardLayout>,
    ) -> TokenStream {
        let wrapper = stmt_ctx.wrapper.expect("wrapper expected");
        let wrapper_ty = &wrapper.ty;
        let trait_path = self.full_trait_path(ctx);
        let trait_generics = self.trait_generics();
        let (_, trait_ty_generics, _) = trait_generics.split_for_impl();
        DelegationAssocType {
            wrapper_ty: quote! { #wrapper_ty },
            trait_path: quote! { #trait_path },
            trait_generics: quote! { #trait_ty_generics },
            assoc_type_ident: self.trait_type_iter.clone(),
        }
        .to_token_stream()
    }

    /// Build the `Generics` containing just the trait lifetime parameter.
    pub fn trait_generics(&self) -> syn::Generics {
        let mut generics = syn::Generics::default();
        generics
            .params
            .push(syn::GenericParam::Lifetime(syn::LifetimeParam::new(
                self.trait_lifetime.clone(),
            )));
        generics
    }
}

impl MethodPattern<StandardLayout> for FieldCollection {
    fn for_struct(
        &self,
        ctx: &DeriveContext<'_, StandardLayout>,
        stmt_ctx: &StatementContext<'_, StandardLayout>,
    ) -> darling::Result<TokenStream> {
        let (iter_expr, _) = self.statement_iter(ctx, stmt_ctx);
        let iter_name = format_ident!(
            "{}{}Iter",
            ctx.meta.name,
            crate::misc::iter_infix(
                crate::misc::strip_path(&self.trait_path).to_string(),
                self.trait_method.to_string(),
            ),
        );
        let pattern = &stmt_ctx.pattern;
        if stmt_ctx.pattern.is_empty() {
            Ok(quote! {
                #iter_name {
                    inner: #iter_expr,
                }
            })
        } else {
            Ok(quote! {
                let Self #pattern = self;
                #iter_name {
                    inner: #iter_expr,
                }
            })
        }
    }

    fn for_variant(
        &self,
        ctx: &DeriveContext<'_, StandardLayout>,
        stmt_ctx: &StatementContext<'_, StandardLayout>,
    ) -> darling::Result<TokenStream> {
        let (iter_expr, _) = self.statement_iter(ctx, stmt_ctx);
        let iter_name = format_ident!(
            "{}{}Iter",
            ctx.meta.name,
            crate::misc::iter_infix(
                crate::misc::strip_path(&self.trait_path).to_string(),
                self.trait_method.to_string(),
            ),
        );
        let variant_name = &stmt_ctx.stmt.name;
        Ok(quote! { #iter_name::#variant_name(#iter_expr) })
    }
}

/// Accessor for a single field within an iterator chain.
///
/// Wraps a field's binding name and its collection kind (`Single`, `Vec`, `Option`)
/// to generate the appropriate `iter()` / `iter_mut()` / `once()` expression.
pub struct FieldAccess {
    /// Token stream for the field binding (named ident or positional `field_N`).
    pub name: TokenStream,
    /// Whether the field is a single value, `Vec`, or `Option`.
    pub collection: Collection,
}

impl FieldAccess {
    /// Construct from a parsed [`FieldInfo`](ir::fields::FieldInfo), using the field's
    /// ident (or a generated positional name like `field_0`).
    pub fn from_field_info(field: &ir::fields::FieldInfo<StandardLayout>) -> Self {
        let name = match &field.ident {
            Some(ident) => quote! { #ident },
            None => {
                let name = format_ident!("field_{}", field.index);
                quote! { #name }
            }
        };
        Self {
            name,
            collection: field.collection.clone(),
        }
    }

    /// Generate the iterator expression for this field (`once(f)`, `f.iter()`, or `f.iter_mut()`).
    pub fn iter_expr(&self, mutable: bool, ir_path: &syn::Path) -> TokenStream {
        let name = &self.name;
        match &self.collection {
            Collection::Single => quote! { std::iter::once(#name) },
            Collection::Storage(storage) => {
                let slice = storage.view(name, mutable, ir_path);
                if mutable {
                    quote!(#slice.iter_mut())
                } else {
                    quote!(#slice.iter())
                }
            }
            Collection::Vec | Collection::Option => {
                if mutable {
                    quote! { #name.iter_mut() }
                } else {
                    quote! { #name.iter() }
                }
            }
        }
    }

    /// Generate the one-item iterator over this field as a `ValueField`:
    /// `Single(f)` for a bare field, `Multiple(f.as_slice())` for a `Vec` or
    /// `Option`.
    pub fn group_expr(&self, value_field: &syn::Path, ir_path: &syn::Path) -> TokenStream {
        let name = &self.name;
        match &self.collection {
            Collection::Single => quote! { std::iter::once(#value_field::Single(#name)) },
            Collection::Storage(storage) => {
                let slice = storage.view(name, false, ir_path);
                quote! { std::iter::once(#value_field::Multiple(#slice)) }
            }
            Collection::Vec | Collection::Option => {
                quote! { std::iter::once(#value_field::Multiple(#name.as_slice())) }
            }
        }
    }

    /// Generate the concrete iterator type for this field (e.g., `Once<&'a Value>`,
    /// `Iter<'a, Value>`, `IterMut<'a, Value>`).
    pub fn iter_type(
        &self,
        mutable: bool,
        lifetime: &syn::Lifetime,
        matching_type: &syn::Path,
        matching_item: &TokenStream,
    ) -> TokenStream {
        match self.collection {
            Collection::Single => quote! { std::iter::Once<#matching_item> },
            Collection::Vec | Collection::Storage(_) => {
                if mutable {
                    quote! { std::slice::IterMut<#lifetime, #matching_type> }
                } else {
                    quote! { std::slice::Iter<#lifetime, #matching_type> }
                }
            }
            Collection::Option => {
                if mutable {
                    quote! { std::option::IterMut<#lifetime, #matching_type> }
                } else {
                    quote! { std::option::Iter<#lifetime, #matching_type> }
                }
            }
        }
    }
}
