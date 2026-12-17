use kirin_derive_toolkit::ir::fields::{Collection, FieldCategory};
use proc_macro2::TokenStream;
use quote::quote;

use super::generate::{FieldNames, Op, OpEquivalenceCodegen};

impl OpEquivalenceCodegen<'_> {
    /// The body of `OpEquivalence::same_op`: one match arm per operation,
    /// taken when both statements are that operation.
    pub(super) fn same_op_body(&self) -> TokenStream {
        let arms = self.ops.iter().map(|op| self.same_op_arm(op));
        let fallback =
            (self.ops.len() != 1 || self.has_hidden_variants).then(|| quote! { _ => false, });
        quote! {
            match (self, other) {
                #(#arms,)*
                #fallback
            }
        }
    }

    /// The arm comparing two statements that are both `op`, binding only
    /// the fields it compares.
    fn same_op_arm(&self, op: &Op<'_>) -> TokenStream {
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

        if let Some(wrapper) = &op.stmt.wraps {
            let krate = &self.krate;
            let ty = &wrapper.ty;
            let names = FieldNames::new(wrapper.field.ident.as_ref(), wrapper.field.index);
            let (ours, theirs) = (&names.ours, &names.theirs);
            let check =
                quote! { <#ty as #krate::OpEquivalence>::same_op(#ours, #theirs, same_symbol) };
            bind(&names, check);
        }
        for field in op.stmt.iter_all_fields() {
            let names = FieldNames::new(field.ident.as_ref(), field.index);
            if let Some(check) = field_check(
                self.krate,
                field.category(),
                &field.collection,
                &names.ours,
                &names.theirs,
            ) {
                bind(&names, check);
            }
        }

        let path = op.path();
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
/// Arena ids are compared by count, symbols through `same_symbol`, and
/// everything else with `==`.
fn field_check(
    krate: &syn::Path,
    category: FieldCategory,
    collection: &Collection,
    a: &syn::Ident,
    b: &syn::Ident,
) -> Option<TokenStream> {
    match category {
        FieldCategory::Argument
        | FieldCategory::Result
        | FieldCategory::Block
        | FieldCategory::Successor
        | FieldCategory::CFG
        | FieldCategory::DiGraph
        | FieldCategory::UnGraph => match collection {
            Collection::Single => None,
            Collection::Vec => Some(quote! { #a.len() == #b.len() }),
            Collection::Option => Some(quote! { #a.is_some() == #b.is_some() }),
            Collection::Storage(storage) => {
                let lhs = storage.view(&quote!(#a), false, krate);
                let rhs = storage.view(&quote!(#b), false, krate);
                Some(quote! { #lhs.len() == #rhs.len() })
            }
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
            Collection::Storage(_) => unreachable!("only SSA lists have storage"),
        }),
        FieldCategory::Signature | FieldCategory::Value => Some(quote! { #a == #b }),
    }
}
