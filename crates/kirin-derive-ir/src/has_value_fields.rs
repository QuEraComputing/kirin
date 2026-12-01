use kirin_derive_toolkit::context::StatementContext;
use kirin_derive_toolkit::ir::StandardLayout;
use kirin_derive_toolkit::ir::fields::{Collection, FieldInfo};
use kirin_derive_toolkit::misc::from_str;
use kirin_derive_toolkit::template::TraitImplTemplate;
use kirin_derive_toolkit::template::method_pattern::{Custom, MethodSpec};
use proc_macro2::{Span, TokenStream};
use quote::quote;

/// Which value fields a `HasValueFields` method lists.
#[derive(Clone, Copy)]
enum Kind {
    Arguments,
    Results,
}

impl Kind {
    fn method(self) -> &'static str {
        match self {
            Kind::Arguments => "argument_fields",
            Kind::Results => "result_fields",
        }
    }

    /// The value type of the method's fields, `SSAValue` or `ResultValue`.
    fn value_type(self, ir: &syn::Path) -> TokenStream {
        match self {
            Kind::Arguments => quote! { #ir::SSAValue },
            Kind::Results => quote! { #ir::ResultValue },
        }
    }

    fn fields<'s>(
        self,
        stmt: &'s StatementContext<'_, StandardLayout>,
    ) -> Vec<&'s FieldInfo<StandardLayout>> {
        match self {
            Kind::Arguments => stmt.stmt.arguments().collect(),
            Kind::Results => stmt.stmt.results().collect(),
        }
    }
}

/// Generate `HasValueFields`: a statement's argument and result fields, one
/// `ValueField` per field in declaration order, so that flattening them
/// gives `HasArguments::arguments` and `HasResults::results`. Wrappers
/// delegate to the type they wrap.
pub(crate) fn has_value_fields_template(
    crate_path: &syn::Path,
) -> TraitImplTemplate<StandardLayout> {
    let bounds_crate = crate_path.clone();
    TraitImplTemplate::new(from_str("HasValueFields"), from_str("::kirin::ir"))
        .where_clause(move |ctx| {
            let bounds: Vec<syn::WherePredicate> = ctx
                .statements
                .values()
                .filter_map(|stmt| stmt.wrapper_type)
                .map(|ty| syn::parse_quote!(#ty: #bounds_crate::HasValueFields))
                .collect();
            (!bounds.is_empty()).then(|| syn::parse_quote!(where #(#bounds),*))
        })
        .method(method(crate_path, Kind::Arguments))
        .method(method(crate_path, Kind::Results))
}

fn method(crate_path: &syn::Path, kind: Kind) -> MethodSpec<StandardLayout> {
    let value = kind.value_type(crate_path);
    let struct_crate = crate_path.clone();
    let variant_crate = crate_path.clone();
    MethodSpec {
        name: from_str(kind.method()),
        self_arg: quote! { &self },
        params: vec![],
        return_type: Some(quote! { ::std::vec::Vec<#crate_path::ValueField<'_, #value>> }),
        pattern: Box::new(Custom::separate(
            move |_, stmt| {
                let body = projection(stmt, &struct_crate, kind);
                if !stmt.is_wrapper && kind.fields(stmt).is_empty() {
                    return Ok(body);
                }
                let pattern = &stmt.pattern;
                // Use the same bindings as enum arms, including tuple fields.
                Ok(quote! { let Self #pattern = self; #body })
            },
            move |_, stmt| Ok(projection(stmt, &variant_crate, kind)),
        )),
        generics: None,
        method_where_clause: None,
    }
}

/// The method body for one statement, whose fields are already bound by
/// reference: a wrapper delegates, and any other statement lists its fields.
fn projection(
    stmt: &StatementContext<'_, StandardLayout>,
    ir: &syn::Path,
    kind: Kind,
) -> TokenStream {
    if let (Some(ty), Some(binding)) = (stmt.wrapper_type, &stmt.wrapper_binding) {
        let method = syn::Ident::new(kind.method(), Span::call_site());
        return quote! { <#ty as #ir::HasValueFields>::#method(#binding) };
    }
    let fields = kind.fields(stmt).into_iter().map(|field| {
        let binding = field.name_ident(Span::call_site());
        match field.collection {
            Collection::Single => quote! { #ir::ValueField::Single(#binding) },
            // `Option::as_slice` gives zero or one values.
            Collection::Vec | Collection::Option => {
                quote! { #ir::ValueField::Multiple(#binding.as_slice()) }
            }
        }
    });
    quote! { ::std::vec![#(#fields),*] }
}
