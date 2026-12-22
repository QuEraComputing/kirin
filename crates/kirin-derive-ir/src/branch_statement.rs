use kirin_derive_toolkit::context::{DeriveContext, StatementContext};
use kirin_derive_toolkit::ir::StandardLayout;
use kirin_derive_toolkit::misc::from_str;
use kirin_derive_toolkit::prelude::darling;
use kirin_derive_toolkit::template::TraitImplTemplate;
use kirin_derive_toolkit::template::method_pattern::{Custom, MethodSpec};
use proc_macro2::TokenStream;
use quote::quote;

/// Body for one statement: forward through `#[wraps]`, otherwise `None`.
///
/// Rejects a statement with a successor: `BranchStatement` must return that
/// successor's operands, and the derive cannot tell which field holds them,
/// so the dialect has to mark itself `#[kirin(branch_statement)]` and
/// implement the trait by hand. To keep the derived `#[wraps]` forwarding
/// for its other statements, the dialect can instead move the branch into
/// its own type, implement the trait by hand there, and wrap that type.
///
/// Structs bind their wrapped field with `let Self #pattern = self;`; enum
/// variants already have it bound by the generated `match`.
fn branch_statement_body(
    stmt_ctx: &StatementContext<'_, StandardLayout>,
    full_trait_path: &syn::Path,
    trait_method: &syn::Ident,
    is_struct: bool,
    mutable: bool,
) -> darling::Result<TokenStream> {
    if !stmt_ctx.is_wrapper {
        if stmt_ctx.stmt.successors().next().is_some() {
            let name = &stmt_ctx.stmt.name;
            return Err(darling::Error::custom(format!(
                "`{name}` has a successor, and the derive cannot tell which \
                 field holds its operands: move `{name}` into its own type that \
                 implements `BranchStatement` by hand and `#[wraps]` it, or mark \
                 the dialect `#[kirin(branch_statement)]` and implement \
                 `BranchStatement` by hand for every statement"
            ))
            .with_span(name));
        }
        // A block, since enum variant bodies become `match` arm expressions.
        return Ok(quote! {{
            let _ = index;
            ::core::option::Option::None
        }});
    }
    let wrapper_ty = stmt_ctx
        .wrapper_type
        .expect("wrapper type should be present");
    let field = stmt_ctx
        .wrapper_binding_for(mutable)
        .expect("wrapper binding should be present");
    let call = quote! { <#wrapper_ty as #full_trait_path>::#trait_method(#field, index) };
    if is_struct {
        let pattern = &stmt_ctx.pattern;
        Ok(quote! {
            let Self #pattern = self;
            #call
        })
    } else {
        Ok(call)
    }
}

fn branch_statement_method(
    crate_path: &syn::Path,
    name: &str,
    mutable: bool,
    return_type: TokenStream,
) -> MethodSpec<StandardLayout> {
    let mut full_trait_path = crate_path.clone();
    full_trait_path
        .segments
        .push(syn::PathSegment::from(syn::Ident::new(
            "BranchStatement",
            proc_macro2::Span::call_site(),
        )));
    let trait_method: syn::Ident = from_str(name);
    let self_arg = if mutable {
        quote! { &mut self }
    } else {
        quote! { &self }
    };
    let (struct_path, struct_method) = (full_trait_path.clone(), trait_method.clone());
    let pattern = Custom::separate(
        move |_ctx: &DeriveContext<'_, StandardLayout>, stmt_ctx| {
            branch_statement_body(stmt_ctx, &struct_path, &struct_method, true, mutable)
        },
        move |_ctx: &DeriveContext<'_, StandardLayout>, stmt_ctx| {
            branch_statement_body(stmt_ctx, &full_trait_path, &trait_method, false, mutable)
        },
    );
    MethodSpec {
        name: from_str(name),
        self_arg,
        params: vec![quote! { index: usize }],
        return_type: Some(return_type),
        pattern: Box::new(pattern),
        generics: None,
        method_where_clause: None,
    }
}

/// Create a `TraitImplTemplate` that generates `impl BranchStatement for Type`.
///
/// Wrapper statements forward to the wrapped type; every other statement
/// returns `None`, and a statement with a successor is rejected. Dialects
/// marked `#[kirin(branch_statement)]` implement the trait by hand, and the
/// caller skips this template for them.
pub(crate) fn branch_statement_template(
    crate_path: &syn::Path,
) -> TraitImplTemplate<StandardLayout> {
    let trait_path: syn::Path = from_str("BranchStatement");
    let default_crate: syn::Path = from_str("::kirin::ir");
    TraitImplTemplate::new(trait_path, default_crate)
        .method(branch_statement_method(
            crate_path,
            "successor_operands",
            false,
            quote! { ::core::option::Option<&[#crate_path::SSAValue]> },
        ))
        .method(branch_statement_method(
            crate_path,
            "successor_operands_mut",
            true,
            quote! { ::core::option::Option<&mut ::std::vec::Vec<#crate_path::SSAValue>> },
        ))
}
