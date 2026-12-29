//! Where a value's own type occurs in its fields.
use proc_macro2::{Ident, Span};

/// Containers whose parser starts with the parser of their first type argument.
const TRANSPARENT: [&str; 5] = ["Box", "Option", "Vec", "BTreeMap", "HashMap"];

/// Find `name` or `Self` in `ty`, also as a type argument. Building the parser
/// of such a field may build the parser of the value again.
pub(super) fn self_reference(name: &Ident, ty: &syn::Type) -> Option<Span> {
    let path = match unwrap(ty) {
        syn::Type::Array(array) => return self_reference(name, &array.elem),
        syn::Type::Tuple(tuple) => {
            return tuple.elems.iter().find_map(|ty| self_reference(name, ty));
        }
        ty => plain_path(ty)?,
    };
    names_self(name, path).or_else(|| type_arguments(path).find_map(|ty| self_reference(name, ty)))
}

/// Find `name` or `Self` where parsing `ty` parses it before any token.
pub(super) fn leading_self_reference(name: &Ident, ty: &syn::Type) -> Option<Span> {
    let path = match unwrap(ty) {
        syn::Type::Array(array) => return leading_self_reference(name, &array.elem),
        ty => plain_path(ty)?,
    };
    names_self(name, path).or_else(|| {
        let last = &path.segments.last()?.ident;
        TRANSPARENT
            .iter()
            .any(|container| last == container)
            .then(|| type_arguments(path).next())?
            .and_then(|ty| leading_self_reference(name, ty))
    })
}

/// Whether a built-in list or array field may succeed without reading a token.
pub(super) fn can_be_empty(ty: &syn::Type, adapter: Option<&syn::Path>) -> bool {
    if let Some(adapter) = adapter.and_then(|path| path.segments.last())
        && adapter.ident == "StrictList"
    {
        return !matches!(&adapter.arguments, syn::PathArguments::AngleBracketed(args)
            if matches!(args.args.first(), Some(syn::GenericArgument::Const(min)) if positive_length(min)));
    }
    if let syn::Type::Array(array) = unwrap(ty) {
        return !positive_length(&array.len);
    }
    plain_path(unwrap(ty))
        .and_then(|path| path.segments.last())
        .is_some_and(|last| {
            ["Vec", "BTreeMap", "HashMap"]
                .iter()
                .any(|list| last.ident == list)
        })
}

// Unresolved const expressions may evaluate to zero.
fn positive_length(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Int(n),
            ..
        }) => n.base10_parse::<usize>().is_ok_and(|n| n > 0),
        syn::Expr::Group(group) => positive_length(&group.expr),
        syn::Expr::Paren(paren) => positive_length(&paren.expr),
        syn::Expr::Block(block) => matches!(block.block.stmts.as_slice(),
            [syn::Stmt::Expr(expr, None)] if positive_length(expr)),
        _ => false,
    }
}

/// Collect independent subtypes, including arguments that change when
/// the value recurs, as in `Flip<A, B>` containing `Flip<B, A>`.
pub(crate) fn independent_types<'a>(
    name: &Ident,
    generics: &syn::Generics,
    ty: &'a syn::Type,
    types: &mut Vec<&'a syn::Type>,
) {
    if self_reference(name, ty).is_none() {
        types.push(ty);
        return;
    }
    match unwrap(ty) {
        syn::Type::Array(array) => independent_types(name, generics, &array.elem, types),
        syn::Type::Tuple(tuple) => {
            for item in &tuple.elems {
                independent_types(name, generics, item, types);
            }
        }
        ty => {
            let Some(path) = plain_path(ty) else { return };
            if names_self(name, path).is_none() {
                for arg in type_arguments(path) {
                    independent_types(name, generics, arg, types);
                }
                return;
            }
            // Lifetimes may be elided. Keep const positions because syn
            // also parses a bare const identifier as a type argument.
            let params = generics
                .params
                .iter()
                .filter(|p| !matches!(p, syn::GenericParam::Lifetime(_)));
            let args =
                generic_arguments(path).filter(|a| !matches!(a, syn::GenericArgument::Lifetime(_)));
            for (param, arg) in params.zip(args) {
                if let (syn::GenericParam::Type(param), syn::GenericArgument::Type(arg)) =
                    (param, arg)
                    && !plain_path(unwrap(arg)).is_some_and(|p| p.is_ident(&param.ident))
                {
                    independent_types(name, generics, arg, types);
                }
            }
        }
    }
}

/// Requirements of the built-in map adapters that do not depend on the
/// recursive parser. A bound on the whole map would require that parser again.
/// Collect independent wrapper arguments inside recursive keys and values
/// separately so they get the same parser bounds as other recursive fields.
pub(crate) fn map_parser_bounds<'a>(
    name: &Ident,
    generics: &syn::Generics,
    ty: &'a syn::Type,
    independent: &mut Vec<&'a syn::Type>,
    path: &syn::Path,
    lt: &syn::Lifetime,
) -> Vec<syn::WherePredicate> {
    let Some(map) = plain_path(unwrap(ty)) else {
        return Vec::new();
    };
    let Some(last) = map.segments.last() else {
        return Vec::new();
    };
    let key_order = match last.ident.to_string().as_str() {
        "BTreeMap" => quote::quote!(::core::cmp::Ord),
        "HashMap" => quote::quote!(::core::cmp::Eq + ::core::hash::Hash),
        _ => return Vec::new(),
    };
    let mut args = type_arguments(map);
    let (Some(key), Some(value)) = (args.next(), args.next()) else {
        return Vec::new();
    };
    // Only the parser requirement is cyclic when the key contains Self.
    let mut bounds = vec![syn::parse_quote! {
        #key: ::core::clone::Clone + #key_order + #lt
    }];
    if self_reference(name, key).is_some() {
        independent_types(name, generics, key, independent);
    } else {
        bounds.push(syn::parse_quote! {
            #key: #path::HasParser<#lt, Output = #key>
        });
    }
    if self_reference(name, value).is_some() {
        independent_types(name, generics, value, independent);
    } else {
        bounds.push(syn::parse_quote! {
            #value: #path::HasParser<#lt, Output = #value>
                + ::core::clone::Clone + ::core::cmp::PartialEq + #lt
        });
    }
    if let Some(hasher) = args.next()
        && self_reference(name, hasher).is_none()
    {
        bounds.push(syn::parse_quote! {
            #hasher: ::core::hash::BuildHasher + ::core::clone::Clone + ::core::default::Default + #lt
        });
    }
    bounds
}

fn unwrap(ty: &syn::Type) -> &syn::Type {
    match ty {
        syn::Type::Group(group) => unwrap(&group.elem),
        syn::Type::Paren(paren) => unwrap(&paren.elem),
        ty => ty,
    }
}

/// A path without a receiver. The receiver of a projection such as
/// `<Self as Trait>::Out` does not determine the projection's type.
fn plain_path(ty: &syn::Type) -> Option<&syn::Path> {
    match ty {
        syn::Type::Path(ty) if ty.qself.is_none() => Some(&ty.path),
        _ => None,
    }
}

fn names_self(name: &Ident, path: &syn::Path) -> Option<Span> {
    if path.leading_colon.is_some() {
        return None;
    }
    let last = &path.segments.last()?.ident;
    // A derive cannot resolve modules. Treat explicitly local paths ending
    // in the value's name as recursive, including crate::module::Value.
    let first = &path.segments.first()?.ident;
    let found = if path.segments.len() == 1 {
        last == "Self" || last == name
    } else {
        last == name && (first == "crate" || first == "self" || first == "super")
    };
    found.then(|| last.span())
}

fn generic_arguments(path: &syn::Path) -> impl Iterator<Item = &syn::GenericArgument> {
    let arguments = path.segments.last().map(|segment| &segment.arguments);
    let arguments = match arguments {
        Some(syn::PathArguments::AngleBracketed(arguments)) => Some(&arguments.args),
        _ => None,
    };
    arguments.into_iter().flatten()
}

fn type_arguments(path: &syn::Path) -> impl Iterator<Item = &syn::Type> {
    generic_arguments(path).filter_map(|argument| match argument {
        syn::GenericArgument::Type(ty) => Some(ty),
        _ => None,
    })
}
