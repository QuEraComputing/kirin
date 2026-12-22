use kirin_derive_toolkit::ir::fields::{Collection, FieldCategory};
use proc_macro2::TokenStream;
use quote::quote;

use super::generate::{FieldNames, StatementEquivalenceCodegen, Stmt};

impl StatementEquivalenceCodegen<'_> {
    /// The body of `StatementEquivalence::same_statement`: one match arm per kind
    /// of statement, taken when both statements are of that kind.
    pub(super) fn same_statement_body(&self) -> TokenStream {
        let arms = self.stmts.iter().map(|stmt| self.same_statement_arm(stmt));
        let fallback =
            (self.stmts.len() != 1 || self.has_hidden_variants).then(|| quote! { _ => false, });
        quote! {
            match (self, other) {
                #(#arms,)*
                #fallback
            }
        }
    }

    /// The arm comparing two statements that are both `stmt`, binding only
    /// the fields it compares.
    fn same_statement_arm(&self, stmt: &Stmt<'_>) -> TokenStream {
        let mut self_fields = Vec::new();
        let mut other_fields = Vec::new();
        let mut checks = Vec::new();
        let mut bind = |names: &FieldNames, check: TokenStream| {
            let FieldNames {
                member,
                ours,
                theirs,
            } = names;
            self_fields.push(quote! { #member: #ours });
            other_fields.push(quote! { #member: #theirs });
            checks.push(check);
        };

        if let Some(wrapper) = &stmt.definition.wraps {
            let krate = &self.krate;
            let ty = &wrapper.ty;
            let names = FieldNames::new(wrapper.field.ident.as_ref(), wrapper.field.index);
            let (ours, theirs) = (&names.ours, &names.theirs);
            let (ours, theirs) = (
                wrapper.borrow(quote!(#ours)),
                wrapper.borrow(quote!(#theirs)),
            );
            let check = quote! { <#ty as #krate::StatementEquivalence>::same_statement(#ours, #theirs, same_symbol, same_arguments) };
            bind(&names, check);
        }
        for field in stmt.definition.iter_all_fields() {
            let names = FieldNames::new(field.ident.as_ref(), field.index);
            if let Some(check) = field_check(
                field.category(),
                &field.collection,
                &names.ours,
                &names.theirs,
            ) {
                bind(&names, check);
            }
        }

        let path = stmt.path();
        // Each check is parenthesized, as a `match` check followed by `&&`
        // would otherwise end the arm.
        let checks = if checks.is_empty() {
            quote! { true }
        } else {
            quote! { #((#checks))&&* }
        };
        quote! {
            (#path { #(#self_fields,)* .. }, #path { #(#other_fields,)* .. }) => #checks
        }
    }
}

/// The comparison of one field, bound to `a` in `self` and `b` in `other`,
/// or `None` if the field is not compared.
///
/// Operands are compared through `same_arguments`, other arena ids by
/// count, symbols through `same_symbol`, and everything else with `==`.
fn field_check(
    category: FieldCategory,
    collection: &Collection,
    a: &syn::Ident,
    b: &syn::Ident,
) -> Option<TokenStream> {
    match category {
        FieldCategory::Argument => Some(match collection {
            Collection::Single => quote! {
                same_arguments(::core::slice::from_ref(#a), ::core::slice::from_ref(#b))
            },
            Collection::Vec | Collection::Option => quote! {
                same_arguments(#a.as_slice(), #b.as_slice())
            },
        }),
        FieldCategory::Result
        | FieldCategory::Block
        | FieldCategory::Successor
        | FieldCategory::CFG
        | FieldCategory::DiGraph
        | FieldCategory::UnGraph => match collection {
            Collection::Single => None,
            Collection::Vec => Some(quote! { #a.len() == #b.len() }),
            Collection::Option => Some(quote! { #a.is_some() == #b.is_some() }),
        },
        FieldCategory::Symbol => Some(match collection {
            Collection::Single => quote! { same_symbol(*#a, *#b) },
            Collection::Vec => quote! {
                #a.len() == #b.len()
                    && #a.iter().zip(#b.iter()).all(|(a, b)| same_symbol(*a, *b))
            },
            Collection::Option => quote! {
                match (#a, #b) {
                    (Some(a), Some(b)) => same_symbol(*a, *b),
                    (None, None) => true,
                    _ => false,
                }
            },
        }),
        FieldCategory::Signature | FieldCategory::Value => Some(quote! { #a == #b }),
    }
}
