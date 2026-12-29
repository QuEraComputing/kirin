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

/// Whether the parser of `ty` accepts an empty list.
pub(super) fn can_be_empty(ty: &syn::Type) -> bool {
    plain_path(unwrap(ty))
        .and_then(|path| path.segments.last())
        .is_some_and(|last| {
            ["Vec", "BTreeMap", "HashMap"]
                .iter()
                .any(|list| last.ident == list)
        })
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
    let found = match path.segments.len() {
        1 => last == "Self" || last == name,
        2 => path.segments[0].ident == "self" && last == name,
        _ => false,
    };
    found.then(|| last.span())
}

fn type_arguments(path: &syn::Path) -> impl Iterator<Item = &syn::Type> {
    let arguments = path.segments.last().map(|segment| &segment.arguments);
    let arguments = match arguments {
        Some(syn::PathArguments::AngleBracketed(arguments)) => Some(&arguments.args),
        _ => None,
    };
    arguments
        .into_iter()
        .flatten()
        .filter_map(|argument| match argument {
            syn::GenericArgument::Type(ty) => Some(ty),
            _ => None,
        })
}
