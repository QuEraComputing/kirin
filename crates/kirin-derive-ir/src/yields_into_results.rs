use kirin_derive_toolkit::context::{DeriveContext, StatementContext};
use kirin_derive_toolkit::ir::StandardLayout;
use kirin_derive_toolkit::misc::from_str;
use kirin_derive_toolkit::prelude::darling;
use kirin_derive_toolkit::template::TraitImplTemplate;
use kirin_derive_toolkit::template::method_pattern::{Custom, MethodSpec};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// What a method returns: a rebuilt definition, which a wrapper puts back in
/// its wrapped field, or a plain value.
#[derive(Clone, Copy)]
enum Returns {
    Rebuilt,
    Value,
}

/// Generate the body for one statement: forward through `#[wraps]`, otherwise
/// return `None`.
///
/// Structs bind their wrapped field with `let Self #pattern = self;`; enum
/// variants already have it bound by the generated `match`.
fn method_body(
    stmt_ctx: &StatementContext<'_, StandardLayout>,
    full_trait_path: &syn::Path,
    trait_method: &syn::Ident,
    args: &TokenStream,
    returns: Returns,
    is_struct: bool,
) -> darling::Result<TokenStream> {
    if !stmt_ctx.is_wrapper {
        // Emit a block, since enum variant bodies become `match` arm
        // expressions.
        return Ok(quote! {{
            let _ = (#args);
            ::core::option::Option::None
        }});
    }
    let wrapper_ty = stmt_ctx
        .wrapper_type
        .expect("wrapper type should be present");
    let field = stmt_ctx
        .wrapper_binding
        .as_ref()
        .expect("wrapper binding should be present");
    let pattern = &stmt_ctx.pattern;
    let call = quote! { <#wrapper_ty as #full_trait_path>::#trait_method(#field, #args) };
    let call = match returns {
        Returns::Value => call,
        // Build `self`'s variant again around the rebuilt wrapped value, boxed
        // again if the field is a `Box`. Any other fields are bound by
        // reference, so they are cloned.
        Returns::Rebuilt => {
            let wrapper = stmt_ctx.wrapper.expect("wrapper should be present");
            let name = wrapper.field.name();
            let name = quote! { #name };
            let rebox = (wrapper.box_depth() > 0).then(|| {
                let stored = wrapper.store(name.clone());
                quote! { let #name = #stored; }
            });
            let path = if is_struct {
                quote! { Self }
            } else {
                let name = &stmt_ctx.stmt.name;
                quote! { Self::#name }
            };
            let clone_others = stmt_ctx.stmt.iter_all_fields().map(|other| {
                let name = match &other.ident {
                    Some(ident) => ident.clone(),
                    None => format_ident!("field_{}", other.index),
                };
                quote! { let #name = ::core::clone::Clone::clone(#name); }
            });
            quote! {
                #call.map(|#name| {
                    #rebox
                    #(#clone_others)*
                    #path #pattern
                })
            }
        }
    };
    if is_struct {
        Ok(quote! {
            let Self #pattern = self;
            #call
        })
    } else {
        Ok(call)
    }
}

fn method(
    crate_path: &syn::Path,
    name: &str,
    params: Vec<TokenStream>,
    args: TokenStream,
    return_type: TokenStream,
    returns: Returns,
) -> MethodSpec<StandardLayout> {
    let mut full_trait_path = crate_path.clone();
    full_trait_path
        .segments
        .push(syn::PathSegment::from(syn::Ident::new(
            "YieldsIntoResults",
            proc_macro2::Span::call_site(),
        )));
    let trait_method: syn::Ident = from_str(name);
    let (struct_path, struct_method, struct_args) =
        (full_trait_path.clone(), trait_method.clone(), args.clone());
    let pattern = Custom::separate(
        move |_ctx: &DeriveContext<'_, StandardLayout>, stmt_ctx| {
            method_body(
                stmt_ctx,
                &struct_path,
                &struct_method,
                &struct_args,
                returns,
                true,
            )
        },
        move |_ctx: &DeriveContext<'_, StandardLayout>, stmt_ctx| {
            method_body(
                stmt_ctx,
                &full_trait_path,
                &trait_method,
                &args,
                returns,
                false,
            )
        },
    );
    MethodSpec {
        name: from_str(name),
        self_arg: quote! { &self },
        params,
        return_type: Some(return_type),
        pattern: Box::new(pattern),
        generics: None,
        method_where_clause: None,
    }
}

/// Create a `TraitImplTemplate` that generates `impl YieldsIntoResults for
/// Type`.
///
/// Wrapper statements forward to the wrapped type and wrap a rebuilt
/// definition back; every other statement returns `None`. Dialects marked
/// `#[kirin(yields_into_results)]` implement the trait by hand, and the caller
/// skips this template for them.
pub(crate) fn yields_into_results_template(
    crate_path: &syn::Path,
) -> TraitImplTemplate<StandardLayout> {
    let trait_path: syn::Path = from_str("YieldsIntoResults");
    let default_crate: syn::Path = from_str("::kirin::ir");
    let dropped = || vec![quote! { dropped: &[usize] }];
    TraitImplTemplate::new(trait_path, default_crate)
        .method(method(
            crate_path,
            "without_results",
            dropped(),
            quote! { dropped },
            quote! { ::core::option::Option<Self> },
            Returns::Rebuilt,
        ))
        .method(method(
            crate_path,
            "without_yielded",
            dropped(),
            quote! { dropped },
            quote! { ::core::option::Option<Self> },
            Returns::Rebuilt,
        ))
        .method(method(
            crate_path,
            "results_from_yields",
            Vec::new(),
            quote! {},
            quote! { ::core::option::Option<#crate_path::ResultsFromYields> },
            Returns::Value,
        ))
}
