use kirin_derive_toolkit::codegen::combine_where_clauses;
use kirin_derive_toolkit::ir::{Data, Input, StandardLayout, Statement};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// Generate the matching part of `#[derive(Dialect)]`.
pub(crate) fn generate(
    input: &Input<StandardLayout>,
    vis: &syn::Visibility,
    crate_path: &syn::Path,
) -> TokenStream {
    StatementEquivalenceCodegen::new(input, vis, crate_path).generate()
}

/// One statement of the derive input: the struct, or one enum variant.
pub(super) struct Stmt<'a> {
    /// The enum variant, or `None` for a struct.
    pub(super) variant: Option<&'a syn::Ident>,
    pub(super) definition: &'a Statement<StandardLayout>,
}

impl Stmt<'_> {
    /// The path naming this statement in a pattern: `Self` or `Self::Add`.
    pub(super) fn path(&self) -> TokenStream {
        match self.variant {
            Some(variant) => quote! { Self::#variant },
            None => quote! { Self },
        }
    }
}

/// The generator for the matching portion of one `#[derive(Dialect)]`.
pub(super) struct StatementEquivalenceCodegen<'a> {
    pub(super) input: &'a Input<StandardLayout>,
    /// The visibility of the input, given to the generated kind type.
    pub(super) vis: &'a syn::Visibility,
    /// The IR crate path from `#[kirin(crate = ...)]`.
    pub(super) krate: &'a syn::Path,
    pub(super) stmts: Vec<Stmt<'a>>,
    /// Whether the enum has `__`-prefixed variants, which define no statement.
    pub(super) has_hidden_variants: bool,
}

impl<'a> StatementEquivalenceCodegen<'a> {
    fn new(
        input: &'a Input<StandardLayout>,
        vis: &'a syn::Visibility,
        krate: &'a syn::Path,
    ) -> Self {
        let (stmts, has_hidden_variants) = match &input.data {
            Data::Struct(data) => (
                vec![Stmt {
                    variant: None,
                    definition: &data.0,
                }],
                false,
            ),
            Data::Enum(data) => (
                data.variants
                    .iter()
                    .map(|definition| Stmt {
                        variant: Some(&definition.name),
                        definition,
                    })
                    .collect(),
                data.has_hidden_variants,
            ),
        };
        Self {
            input,
            vis,
            krate,
            stmts,
            has_hidden_variants,
        }
    }

    fn generate(&self) -> TokenStream {
        let krate = &self.krate;
        let name = &self.input.name;
        let (impl_generics, ty_generics, _) = self.input.generics.split_for_impl();
        let mut predicates = self.wrapper_predicates();
        predicates.push(quote! { #name #ty_generics: #krate::Dialect });
        // A dialect's own PartialEq impl does not imply equality for its
        // generic attributes. Bind the comparison on the matching impl.
        if !self.input.generics.params.is_empty() {
            predicates.extend(
                self.stmts
                    .iter()
                    .flat_map(|stmt| stmt.definition.iter_all_fields())
                    .filter_map(|field| field.value_type())
                    .map(|ty| quote! { #ty: ::core::cmp::PartialEq }),
            );
        }
        let where_clause = self.where_clause(&predicates);
        let kind = self.kind();
        let (kind_definition, kind_ty, kind_body) = (&kind.definition, &kind.ty, &kind.body);
        let same_statement_body = self.same_statement_body();
        quote! {
            #kind_definition

            #[automatically_derived]
            impl #impl_generics #krate::StatementEquivalence for #name #ty_generics #where_clause {
                type Kind = #kind_ty;

                fn kind(&self) -> <Self as #krate::StatementEquivalence>::Kind {
                    #kind_body
                }

                #[allow(unused_variables)]
                fn same_statement<'__kirin_a>(
                    &'__kirin_a self,
                    other: &'__kirin_a Self,
                    same_symbol: &mut dyn FnMut(
                        #krate::Symbol,
                        #krate::Symbol,
                    ) -> bool,
                    same_arguments: &mut dyn FnMut(
                        &'__kirin_a [#krate::SSAValue],
                        &'__kirin_a [#krate::SSAValue],
                    ) -> bool,
                ) -> bool {
                    #same_statement_body
                }
            }
        }
    }

    /// `Wrapped: StatementEquivalence` for each type a `#[wraps]` delegates to.
    pub(super) fn wrapper_predicates(&self) -> Vec<TokenStream> {
        let krate = &self.krate;
        self.stmts
            .iter()
            .filter_map(|stmt| stmt.definition.wraps.as_ref())
            .map(|wrapper| {
                let ty = &wrapper.ty;
                quote! { #ty: #krate::StatementEquivalence }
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
