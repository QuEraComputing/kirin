use std::collections::HashSet;

use kirin_derive_toolkit::ir::fields::FieldInfo;
use kirin_derive_toolkit::ir::{Data, Input, Layout};
use proc_macro2::{TokenStream, TokenTree};
use quote::{ToTokens, quote};

use crate::ChumskyLayout;
use crate::attrs::ChumskyFieldAttrs;
use crate::codegen::format_for_statement;
use crate::format::{Format, FormatElement};

pub(crate) struct Attribute<'a> {
    pub ty: &'a syn::Type,
    pub with: Option<&'a syn::Path>,
}

impl<'a> Attribute<'a> {
    pub fn of<L: Layout<ExtraFieldAttrs = ChumskyFieldAttrs>>(
        field: &'a FieldInfo<L>,
    ) -> Option<Self> {
        Some(Self {
            ty: field.value_type()?,
            with: field.extra()?.with.as_ref(),
        })
    }

    pub fn adapter(&self) -> TokenStream {
        self.with
            .map_or_else(|| self.ty.to_token_stream(), ToTokens::to_token_stream)
    }

    pub fn parsed(&self, path: &syn::Path, lt: &syn::Lifetime) -> TokenStream {
        let ty = self.ty;
        let adapter = self.adapter();
        quote! { <#adapter as #path::ParseField<#lt, #ty>>::Parsed }
    }

    pub fn uses_emit_ir(&self, generics: &syn::Generics) -> bool {
        self.with.is_some() || self.uses_generics(generics)
    }

    fn uses_generics(&self, generics: &syn::Generics) -> bool {
        let ty = self.ty;
        let adapter = self.with;
        uses_generics(quote!(#ty #adapter), generics)
    }

    pub fn has_type_name(&self, name: &str) -> bool {
        matches!(self.ty, syn::Type::Path(ty) if ty.qself.is_none()
            && ty.path.segments.last().is_some_and(|segment| segment.ident == name))
    }
}

pub(crate) fn uses_generics(tokens: TokenStream, generics: &syn::Generics) -> bool {
    fn contains(tokens: TokenStream, name: &syn::Ident) -> bool {
        tokens.into_iter().any(|token| match token {
            TokenTree::Ident(ident) => ident == *name,
            TokenTree::Group(group) => contains(group.stream(), name),
            _ => false,
        })
    }

    generics.params.iter().any(|param| {
        let name = match param {
            syn::GenericParam::Type(p) => &p.ident,
            syn::GenericParam::Const(p) => &p.ident,
            syn::GenericParam::Lifetime(p) => &p.lifetime.ident,
        };
        contains(tokens.clone(), name)
    })
}

pub(crate) struct AttributeBound {
    ty: syn::Type,
    with: Option<syn::Path>,
    optional: bool,
    uses_generics: bool,
}

impl AttributeBound {
    pub fn collect(input: &Input<ChumskyLayout>) -> Vec<Self> {
        let statements: Vec<_> = match &input.data {
            Data::Struct(data) => vec![&data.0],
            Data::Enum(data) => data.variants.iter().collect(),
        };
        let mut seen = HashSet::new();
        let mut bounds = Vec::new();

        for stmt in statements {
            let fields = stmt.collect_fields();
            let names = crate::visitor::build_field_map(stmt, &fields);
            let format = format_for_statement(input, stmt);
            let Ok(format) = Format::parse(format.as_deref().unwrap_or_default(), None) else {
                continue;
            };
            let fields = format.elements().iter().flat_map(|element| {
                let (elements, optional) = match element {
                    FormatElement::Optional(inner) => (inner.as_slice(), true),
                    _ => (std::slice::from_ref(element), false),
                };
                elements.iter().map(move |element| (element, optional))
            });
            for (element, optional) in fields {
                let FormatElement::Field(name, _) = element else {
                    continue;
                };
                let Some(attribute) = names.get(*name).and_then(|field| Attribute::of(field))
                else {
                    continue;
                };
                let ty = attribute.ty.clone();
                let with = attribute.with.cloned();
                if seen.insert((quote!(#ty #with).to_string(), optional)) {
                    bounds.push(Self {
                        ty,
                        with,
                        optional,
                        uses_generics: attribute.uses_generics(&input.generics),
                    });
                }
            }
        }
        bounds
    }

    /// Whether this is a required field of type `ty` with the default parser.
    pub fn is_default_required(&self, ty: &syn::Path) -> bool {
        !self.optional
            && self.with.is_none()
            && self.ty.to_token_stream().to_string() == ty.to_token_stream().to_string()
    }

    fn attribute(&self) -> Attribute<'_> {
        Attribute {
            ty: &self.ty,
            with: self.with.as_ref(),
        }
    }

    pub fn parse(&self, path: &syn::Path, lt: &syn::Lifetime) -> Option<syn::WherePredicate> {
        // Concrete parser impls resolve directly. An explicit bound would keep
        // rustc from resolving their concrete Parsed types in the AST.
        if !self.uses_generics {
            return None;
        }
        let adapter = self.attribute().adapter();
        let ty = &self.ty;
        Some(if self.optional {
            syn::parse_quote! { #adapter: #path::OptionalField<#lt, #ty> + #lt }
        } else if self.with.is_some() {
            syn::parse_quote! { #adapter: #path::ParseField<#lt, #ty> + #lt }
        } else {
            syn::parse_quote! { #adapter: #path::RequiredField<#lt, #ty> + #lt }
        })
    }

    pub fn emit(
        &self,
        path: &syn::Path,
        lt: &syn::Lifetime,
        lang: &TokenStream,
    ) -> syn::WherePredicate {
        let ty = &self.ty;
        let parsed = self.attribute().parsed(path, lt);
        if self.uses_generics || self.with.is_some() {
            syn::parse_quote! { #parsed: #path::EmitIR<#lang, Output = #ty> }
        } else {
            syn::parse_quote! { #ty: #path::EmitDefaultField<#lt, #parsed, #lang> }
        }
    }

    pub fn debug(&self, path: &syn::Path, lt: &syn::Lifetime) -> Option<TokenStream> {
        self.uses_generics.then(|| {
            let parsed = self.attribute().parsed(path, lt);
            quote! { #parsed: ::core::fmt::Debug }
        })
    }
}
