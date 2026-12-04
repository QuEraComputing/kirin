use kirin_derive_toolkit::context::StatementContext;
use kirin_derive_toolkit::ir::{StandardLayout, fields::Collection};
use kirin_derive_toolkit::misc::from_str;
use kirin_derive_toolkit::template::TraitImplTemplate;
use kirin_derive_toolkit::template::method_pattern::{Custom, MethodSpec};
use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;

type Body = fn(&StatementContext<'_, StandardLayout>, &syn::Path) -> TokenStream;

pub(crate) fn template(ir: &syn::Path) -> TraitImplTemplate<StandardLayout> {
    let visit = visitor_ident();
    TraitImplTemplate::new(from_str("HasModuleSymbols"), from_str("::kirin::ir"))
        .method(method(
            "module_symbol",
            vec![],
            Some(quote! { Option<#ir::Symbol> }),
            module_symbol,
            ir,
        ))
        .method(method(
            "visit_module_symbol_refs",
            vec![quote! { #visit: &mut dyn FnMut(&#ir::ModuleSymbolRef) }],
            None,
            visit_module_symbol_refs,
            ir,
        ))
}

fn visitor_ident() -> Ident {
    Ident::new("visit", Span::mixed_site())
}

fn method(
    name: &str,
    params: Vec<TokenStream>,
    return_type: Option<TokenStream>,
    body: Body,
    ir: &syn::Path,
) -> MethodSpec<StandardLayout> {
    let (struct_ir, variant_ir) = (ir.clone(), ir.clone());
    MethodSpec {
        name: from_str(name),
        self_arg: quote! { &self },
        params,
        return_type,
        pattern: Box::new(Custom::separate(
            move |_, stmt| {
                let (pattern, body) = (&stmt.pattern, body(stmt, &struct_ir));
                Ok(quote! { let Self #pattern = self; #body })
            },
            move |_, stmt| {
                let body = body(stmt, &variant_ir);
                Ok(quote! { { #body } })
            },
        )),
        generics: None,
        method_where_clause: None,
    }
}

fn module_symbol(stmt: &StatementContext<'_, StandardLayout>, ir: &syn::Path) -> TokenStream {
    if let (Some(ty), Some(binding)) = (stmt.wrapper_type, &stmt.wrapper_binding) {
        return quote! { <#ty as #ir::HasModuleSymbols>::module_symbol(#binding) };
    }
    match &stmt.stmt.module_symbol {
        Some(field) => {
            let name = field.name();
            quote! { Some(*#name) }
        }
        None => quote! { None },
    }
}

fn visit_module_symbol_refs(
    stmt: &StatementContext<'_, StandardLayout>,
    ir: &syn::Path,
) -> TokenStream {
    let visit = visitor_ident();
    let mut out = TokenStream::new();
    if let (Some(ty), Some(binding)) = (stmt.wrapper_type, &stmt.wrapper_binding) {
        out.extend(
            quote! { <#ty as #ir::HasModuleSymbols>::visit_module_symbol_refs(#binding, #visit); },
        );
    }
    for field in &stmt.stmt.fields {
        let Some(collection) = field
            .value_type()
            .and_then(|ty| Collection::from_type(ty, "ModuleSymbolRef"))
        else {
            continue;
        };
        let name = field.name_ident(proc_macro2::Span::call_site());
        out.extend(match collection {
            Collection::Single => quote! { #visit(#name); },
            _ => quote! { for reference in #name { #visit(reference); } },
        });
    }
    out
}
