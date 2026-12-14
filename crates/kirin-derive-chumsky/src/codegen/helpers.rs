use std::collections::HashSet;

use kirin_derive_toolkit::ir::fields::FieldInfo;
use kirin_derive_toolkit::ir::{Layout, VariantRef};
use proc_macro2::TokenStream;
use quote::{ToTokens, quote};

use crate::ChumskyLayout;
use crate::ChumskyStatementAttrs;

/// Type and const arguments of the original dialect, in declaration order.
pub(crate) fn ast_arguments(generics: &syn::Generics) -> Vec<TokenStream> {
    generics
        .params
        .iter()
        .filter_map(|param| {
            let ident = match param {
                syn::GenericParam::Type(param) => &param.ident,
                syn::GenericParam::Const(param) => &param.ident,
                syn::GenericParam::Lifetime(_) => return None,
            };
            Some(quote! { #ident })
        })
        .collect()
}

/// Trait for global attrs that may provide a fallback format string.
pub(crate) trait HasGlobalFormat {
    fn global_format(&self) -> Option<&str>;
}

impl HasGlobalFormat for crate::ChumskyGlobalAttrs {
    fn global_format(&self) -> Option<&str> {
        self.format.as_deref()
    }
}

impl HasGlobalFormat for crate::PrettyGlobalAttrs {
    fn global_format(&self) -> Option<&str> {
        self.format.as_deref()
    }
}

/// Gets the format string for a statement from a layout that uses `ChumskyStatementAttrs`.
pub(crate) fn format_for_statement<'a, L>(
    ir_input: &'a kirin_derive_toolkit::ir::Input<L>,
    stmt: &'a kirin_derive_toolkit::ir::Statement<L>,
) -> Option<&'a str>
where
    L: Layout<ExtraStatementAttrs = ChumskyStatementAttrs>,
    L::ExtraGlobalAttrs: HasGlobalFormat,
{
    stmt.extra_attrs
        .format
        .as_deref()
        .or(stmt.attrs.format.as_deref())
        .or(ir_input.extra_attrs.global_format())
}

/// Collects all wrapper types from structs and enum variants.
pub(crate) fn collect_wrapper_types(
    ir_input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
) -> Vec<syn::Type> {
    match &ir_input.data {
        kirin_derive_toolkit::ir::Data::Struct(data) => data
            .0
            .wraps
            .as_ref()
            .map(|w| vec![w.ty.clone()])
            .unwrap_or_default(),
        kirin_derive_toolkit::ir::Data::Enum(data) => data
            .iter_variants()
            .filter_map(|variant| {
                if let VariantRef::Wrapper { wrapper, .. } = variant {
                    Some(wrapper.ty.clone())
                } else {
                    None
                }
            })
            .collect(),
    }
}

/// Filters collected fields to only include those needed in the AST.
pub(crate) fn filter_ast_fields<'a>(
    collected: &'a [FieldInfo<ChumskyLayout>],
    fields_in_format: &HashSet<usize>,
) -> Vec<&'a FieldInfo<ChumskyLayout>> {
    collected
        .iter()
        .filter(|f| fields_in_format.contains(&f.index) || !f.has_default())
        .collect()
}

/// Generates match arms for an enum, handling both wrapper and regular variants.
pub(crate) fn generate_enum_match<L: Layout, F, G>(
    type_name: &syn::Ident,
    data: &kirin_derive_toolkit::ir::DataEnum<L>,
    wrapper_handler: F,
    regular_handler: G,
    include_hidden: bool,
) -> TokenStream
where
    F: Fn(
        &syn::Ident,
        &kirin_derive_toolkit::ir::fields::Wrapper,
        &kirin_derive_toolkit::ir::Statement<L>,
    ) -> TokenStream,
    G: Fn(&syn::Ident, &kirin_derive_toolkit::ir::Statement<L>) -> TokenStream,
{
    let arms: Vec<TokenStream> = data
        .iter_variants()
        .map(|variant| match variant {
            VariantRef::Wrapper {
                name,
                wrapper,
                stmt,
            } => {
                let body = wrapper_handler(name, wrapper, stmt);
                quote! { #type_name::#name(inner) => { #body } }
            }
            VariantRef::Regular { name, stmt } => regular_handler(name, stmt),
        })
        .collect();

    let wildcard =
        (include_hidden && data.has_hidden_variants).then(|| quote! { _ => unreachable!() });
    quote! { match self { #(#arms)* #wildcard } }
}

/// Parameters used by parsed fields. Wrapped statements inherit the host.
#[derive(Default, Clone)]
pub(crate) struct AstShape {
    pub tokens: bool,
    pub language: bool,
    pub erased: Vec<syn::TypeParam>,
    pub erases_ir_type: bool,
}

impl AstShape {
    pub fn of(
        input: &kirin_derive_toolkit::ir::Input<ChumskyLayout>,
        crate_path: &syn::Path,
        syntax: &super::Statements<'_>,
    ) -> Self {
        use kirin_derive_toolkit::ir::Data;
        use kirin_derive_toolkit::ir::fields::FieldCategory;
        let mut shape = Self::default();
        let mut stored = TokenStream::new();
        let statements = match &input.data {
            Data::Struct(data) => std::slice::from_ref(&data.0),
            Data::Enum(data) => data.variants.as_slice(),
        };

        for stmt in statements {
            if let Some(wrapper) = &stmt.wraps {
                let ty = &wrapper.ty;
                stored.extend(quote!(#ty));
                shape.tokens = true;
                shape.language = true;
                continue;
            }
            for field in syntax[&stmt.name].ast_fields() {
                shape.tokens |= field.category() != FieldCategory::Signature;
                shape.language |= matches!(
                    field.category(),
                    FieldCategory::Block
                        | FieldCategory::CFG
                        | FieldCategory::DiGraph
                        | FieldCategory::UnGraph
                );
                if input.generics.type_params().next().is_some() {
                    let ty = crate::field_kind::ast_type(field, crate_path, &input.attrs.ir_type);
                    stored.extend(field.collection.wrap_type(ty));
                }
            }
        }
        // Defaulted IR-only fields do not determine the identity of parsed data.
        for param in input.generics.type_params() {
            let ident = &param.ident;
            if !crate::attribute::uses_generics(stored.clone(), &syn::parse_quote!(<#ident>)) {
                let mut param = param.clone();
                param.default = None;
                param.eq_token = None;
                let ir_type = &input.attrs.ir_type;
                shape.erases_ir_type |=
                    crate::attribute::uses_generics(quote!(#ir_type), &syn::parse_quote!(<#ident>));
                shape.erased.push(param);
            }
        }
        shape
    }

    /// The original generics without erased parameters. A retained bound or
    /// default that names an erased parameter is dropped, since emission
    /// supplies the IR constraints. Defaults are dropped entirely when the
    /// host parameter follows them without a default of its own.
    pub fn parsed(&self, base: &syn::Generics) -> syn::Generics {
        let erased: syn::Generics = {
            let idents = self.erased.iter().map(|param| &param.ident);
            syn::parse_quote!(<#(#idents),*>)
        };
        let names_erased = |tokens: &dyn ToTokens| {
            crate::attribute::uses_generics(tokens.to_token_stream(), &erased)
        };
        let no_defaults = self.language && !self.erased.is_empty();
        let mut g = base.clone();
        g.params = std::mem::take(&mut g.params)
            .into_iter()
            .filter_map(|param| match param {
                syn::GenericParam::Type(t) if self.erased.iter().any(|e| e.ident == t.ident) => {
                    None
                }
                syn::GenericParam::Type(mut t) => {
                    t.bounds = std::mem::take(&mut t.bounds)
                        .into_iter()
                        .filter(|bound| !names_erased(bound))
                        .collect();
                    if no_defaults || t.default.as_ref().is_some_and(|d| names_erased(d)) {
                        t.eq_token = None;
                        t.default = None;
                    }
                    Some(syn::GenericParam::Type(t))
                }
                syn::GenericParam::Const(mut c) => {
                    if no_defaults || c.default.as_ref().is_some_and(|d| names_erased(d)) {
                        c.eq_token = None;
                        c.default = None;
                    }
                    Some(syn::GenericParam::Const(c))
                }
                lifetime => Some(lifetime),
            })
            .collect();
        g
    }

    pub fn generics(&self, base: &syn::Generics) -> syn::Generics {
        let mut g = self.parsed(base);
        if self.tokens {
            g.params.insert(0, syn::parse_quote!('t));
        }
        if self.language {
            g.params.push(syn::parse_quote!(__Language));
        }
        g
    }

    pub fn reference(
        &self,
        base: &syn::Generics,
        name: &syn::Ident,
        language: &TokenStream,
    ) -> TokenStream {
        let mut args = ast_arguments(&self.parsed(base));
        if self.tokens {
            args.insert(0, quote!('t));
        }
        if self.language {
            args.push(language.clone());
        }
        if args.is_empty() {
            quote!(#name)
        } else {
            quote!(#name<#(#args),*>)
        }
    }
}
