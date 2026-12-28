use proc_macro2::{Ident, Span};

/// Containers whose parser calls the parsers of their type arguments.
const DELEGATING: [&str; 6] = ["Box", "Option", "Vec", "BTreeMap", "HashMap", "Signature"];

/// Catch direct self-references in parsed fields before their trait bounds can form a cycle.
pub(super) fn reject_recursive_field(name: &Ident, ty: &syn::Type) -> syn::Result<()> {
    match self_reference(name, ty) {
        Some(span) => Err(syn::Error::new(
            span,
            "recursive value types are not supported",
        )),
        None => Ok(()),
    }
}

/// Find `name` or `Self` where parsing `ty` would parse it. The arguments of an unknown wrapper
/// are skipped, because its parser need not use them.
fn self_reference(name: &Ident, ty: &syn::Type) -> Option<Span> {
    let path = match ty {
        syn::Type::Array(array) => return self_reference(name, &array.elem),
        syn::Type::Group(group) => return self_reference(name, &group.elem),
        syn::Type::Paren(paren) => return self_reference(name, &paren.elem),
        // The receiver's type does not determine the projection's type.
        syn::Type::Path(ty) if ty.qself.is_none() => &ty.path,
        _ => return None,
    };
    let last = path.segments.last()?;
    if path.leading_colon.is_none() {
        let recursive = match path.segments.len() {
            1 => last.ident == "Self" || last.ident == *name,
            2 => path.segments[0].ident == "self" && last.ident == *name,
            _ => false,
        };
        if recursive {
            return Some(last.ident.span());
        }
    }
    let syn::PathArguments::AngleBracketed(arguments) = &last.arguments else {
        return None;
    };
    if !DELEGATING.iter().any(|container| last.ident == container) {
        return None;
    }
    arguments.args.iter().find_map(|argument| match argument {
        syn::GenericArgument::Type(ty) => self_reference(name, ty),
        _ => None,
    })
}
