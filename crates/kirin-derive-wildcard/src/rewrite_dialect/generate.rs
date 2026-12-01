use kirin_derive_toolkit::codegen::combine_where_clauses;
use kirin_derive_toolkit::ir::{Data, HasCratePath, Input, Layout, Statement};
use kirin_derive_toolkit::misc::debug_dump;
use kirin_derive_toolkit::prelude::darling::{self, FromDeriveInput};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// Expand `#[derive(RewriteDialect)]` on `input`.
pub(crate) fn expand(input: &syn::DeriveInput) -> darling::Result<TokenStream> {
    let ir = Input::<RewriteLayout>::from_derive_input(input)?;
    let tokens = RewriteDialectCodegen::new(&ir, &input.vis).generate();
    debug_dump(&tokens);
    Ok(tokens)
}

/// The layout for `#[derive(RewriteDialect)]`: the standard IR attributes
/// plus `#[wildcard(crate = ...)]` at the type level.
#[derive(Debug, Clone)]
pub(super) struct RewriteLayout;

impl Layout for RewriteLayout {
    type StatementExtra = ();
    type ExtraGlobalAttrs = RewriteGlobalAttrs;
    type ExtraStatementAttrs = ();
    type ExtraFieldAttrs = ();

    fn extra_statement_attrs_from_input(_input: &syn::DeriveInput) -> darling::Result<()> {
        Ok(())
    }
}

/// The type-level `#[wildcard(...)]` attributes.
#[derive(Debug, Clone, FromDeriveInput)]
#[darling(attributes(wildcard))]
pub(super) struct RewriteGlobalAttrs {
    /// The path to the `kirin_wildcard` crate.
    #[darling(rename = "crate")]
    crate_path: Option<syn::Path>,
}

impl HasCratePath for RewriteGlobalAttrs {
    fn crate_path(&self) -> Option<&syn::Path> {
        self.crate_path.as_ref()
    }
}

/// One operation of the derive input: the struct, or one enum variant.
pub(super) struct Op<'a> {
    /// The enum variant, or `None` for a struct.
    pub(super) variant: Option<&'a syn::Ident>,
    pub(super) stmt: &'a Statement<RewriteLayout>,
}

impl Op<'_> {
    /// The path naming this operation in a pattern: `Self` or `Self::Add`.
    pub(super) fn path(&self) -> TokenStream {
        match self.variant {
            Some(variant) => quote! { Self::#variant },
            None => quote! { Self },
        }
    }
}

/// The code generator for one `#[derive(RewriteDialect)]` input.
pub(super) struct RewriteDialectCodegen<'a> {
    pub(super) input: &'a Input<RewriteLayout>,
    /// The visibility of the input, given to the generated kind type.
    pub(super) vis: &'a syn::Visibility,
    /// The path to `kirin_wildcard`.
    pub(super) krate: syn::Path,
    pub(super) ops: Vec<Op<'a>>,
    /// Whether the enum has `__`-prefixed variants, which have no operation.
    pub(super) has_hidden_variants: bool,
}

impl<'a> RewriteDialectCodegen<'a> {
    fn new(input: &'a Input<RewriteLayout>, vis: &'a syn::Visibility) -> Self {
        let (ops, has_hidden_variants) = match &input.data {
            Data::Struct(data) => (
                vec![Op {
                    variant: None,
                    stmt: &data.0,
                }],
                false,
            ),
            Data::Enum(data) => (
                data.variants
                    .iter()
                    .map(|stmt| Op {
                        variant: Some(&stmt.name),
                        stmt,
                    })
                    .collect(),
                data.has_hidden_variants,
            ),
        };
        Self {
            input,
            vis,
            krate: input.extra_crate_path(|| syn::parse_quote!(::kirin_wildcard)),
            ops,
            has_hidden_variants,
        }
    }

    fn generate(&self) -> TokenStream {
        let krate = &self.krate;
        let name = &self.input.name;
        let (impl_generics, ty_generics, _) = self.input.generics.split_for_impl();
        let mut predicates = self.wrapper_predicates();
        predicates.push(quote! { #name #ty_generics: #krate::__private::ir::Dialect });
        let where_clause = self.where_clause(&predicates);
        let kind = self.kind();
        let (kind_definition, kind_ty, kind_body) = (&kind.definition, &kind.ty, &kind.body);
        let same_op_body = self.same_op_body();
        quote! {
            #kind_definition

            #[automatically_derived]
            impl #impl_generics #krate::RewriteDialect for #name #ty_generics #where_clause {
                type Kind = #kind_ty;

                fn kind(&self) -> <Self as #krate::RewriteDialect>::Kind {
                    #kind_body
                }

                #[allow(unused_variables)]
                fn same_op(
                    &self,
                    other: &Self,
                    same_symbol: &mut dyn FnMut(
                        #krate::__private::ir::Symbol,
                        #krate::__private::ir::Symbol,
                    ) -> bool,
                ) -> bool {
                    #same_op_body
                }
            }
        }
    }

    /// `Wrapped: RewriteDialect` for each type a `#[wraps]` delegates to.
    pub(super) fn wrapper_predicates(&self) -> Vec<TokenStream> {
        let krate = &self.krate;
        self.ops
            .iter()
            .filter_map(|op| op.stmt.wraps.as_ref())
            .map(|wrapper| {
                let ty = &wrapper.ty;
                quote! { #ty: #krate::RewriteDialect }
            })
            .collect()
    }

    /// The input's where clause with `predicates` added.
    pub(super) fn where_clause(&self, predicates: &[TokenStream]) -> Option<syn::WhereClause> {
        let extra: Option<syn::WhereClause> =
            (!predicates.is_empty()).then(|| syn::parse_quote! { where #(#predicates),* });
        combine_where_clauses(extra.as_ref(), self.input.generics.where_clause.as_ref())
    }
}

/// How generated code names one field of a statement.
pub(super) struct FieldNames {
    /// The field in a pattern: `lhs`, or `0` for a tuple field.
    pub(super) member: TokenStream,
    /// The field's binding in `self`.
    pub(super) ours: syn::Ident,
    /// The field's binding in `other`.
    pub(super) theirs: syn::Ident,
}

impl FieldNames {
    /// The names of the field called `identifier`, or of tuple field
    /// `index`.
    pub(super) fn new(identifier: Option<&syn::Ident>, index: usize) -> Self {
        match identifier {
            Some(identifier) => Self {
                member: quote! { #identifier },
                ours: format_ident!("__self_{}", identifier),
                theirs: format_ident!("__other_{}", identifier),
            },
            None => {
                let member = syn::Index::from(index);
                Self {
                    member: quote! { #member },
                    ours: format_ident!("__self_{}", index),
                    theirs: format_ident!("__other_{}", index),
                }
            }
        }
    }
}
