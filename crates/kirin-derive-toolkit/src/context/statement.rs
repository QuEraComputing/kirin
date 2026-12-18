use crate::ir::fields::Wrapper;
use crate::ir::{Layout, Statement};
use crate::tokens::Pattern;

/// Pre-computed context for a single statement/variant.
///
/// Includes the destructuring [`Pattern`], wrapper status,
/// and pre-built wrapper access tokens, ready for use in match arms.
pub struct StatementContext<'ir, L: Layout> {
    /// Reference to the original IR statement.
    pub stmt: &'ir Statement<L>,
    /// Destructuring pattern for match arms (named or positional).
    pub pattern: Pattern,
    /// Whether this statement has a `#[wraps]` attribute.
    pub is_wrapper: bool,
    /// The wrapper metadata, if `#[wraps]` is present.
    pub wrapper: Option<&'ir Wrapper>,
    /// The delegated type (e.g., `InnerOp`), if `#[wraps]` is present.
    ///
    /// This is [`Wrapper::ty`]: for a `Box<InnerOp>` field it is still
    /// `InnerOp`, not the field's declared type ([`Wrapper::field_ty`]).
    pub wrapper_type: Option<&'ir syn::Type>,
    /// Shared borrow of the delegated value, of type `&wrapper_type`, built
    /// from the field binding of [`Self::pattern`] matched against `&self`
    /// (e.g., `inner`, or `&**(inner)` for a `Box<InnerOp>` field).
    ///
    /// Use [`Self::wrapper_binding_mut`] for `&mut self` methods.
    pub wrapper_binding: Option<proc_macro2::TokenStream>,
    /// Mutable borrow of the delegated value, of type `&mut wrapper_type`,
    /// built from the same field binding matched against `&mut self`
    /// (e.g., `inner`, or `&mut **(inner)` for a `Box<InnerOp>` field).
    pub wrapper_binding_mut: Option<proc_macro2::TokenStream>,
}

impl<L: Layout> StatementContext<'_, L> {
    /// The delegated-value borrow matching the method receiver: the shared
    /// [`Self::wrapper_binding`] for `&self`, or [`Self::wrapper_binding_mut`]
    /// for `&mut self`.
    pub fn wrapper_binding_for(&self, mutable: bool) -> Option<&proc_macro2::TokenStream> {
        if mutable {
            self.wrapper_binding_mut.as_ref()
        } else {
            self.wrapper_binding.as_ref()
        }
    }
}

pub(crate) fn build_statement_context<'ir, L: Layout>(
    stmt: &'ir Statement<L>,
) -> StatementContext<'ir, L> {
    let is_wrapper = stmt.wraps.is_some();
    let wrapper = stmt.wraps.as_ref();

    let mut all_fields = Vec::new();
    if let Some(w) = &stmt.wraps {
        all_fields.push(crate::ir::fields::FieldIndex::new(
            w.field.ident.clone(),
            w.field.index,
        ));
    }
    for f in stmt.iter_all_fields() {
        all_fields.push(crate::ir::fields::FieldIndex::new(f.ident.clone(), f.index));
    }
    all_fields.sort_by_key(|field| field.index);

    let pattern = if all_fields.is_empty() {
        Pattern::new(false, Vec::new())
    } else {
        let named = all_fields.iter().any(|field| field.ident.is_some());
        let names: Vec<proc_macro2::TokenStream> = all_fields
            .iter()
            .map(|field| {
                let name = field.name();
                quote::quote! { #name }
            })
            .collect();
        Pattern::new(named, names)
    };

    let wrapper_type = stmt.wraps.as_ref().map(|w| &w.ty);
    let wrapper_binding = stmt.wraps.as_ref().map(|w| {
        let name = w.field.name();
        w.borrow(quote::quote! { #name })
    });
    let wrapper_binding_mut = stmt.wraps.as_ref().map(|w| {
        let name = w.field.name();
        w.borrow_mut(quote::quote! { #name })
    });

    StatementContext {
        stmt,
        pattern,
        is_wrapper,
        wrapper,
        wrapper_type,
        wrapper_binding,
        wrapper_binding_mut,
    }
}
