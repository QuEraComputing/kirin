use proc_macro2::{Ident, Span};
use syn::visit::{self, Visit};

/// Catch direct self-references in parsed fields before their trait bounds can form a cycle.
pub(super) fn reject_recursive_field(name: &Ident, ty: &syn::Type) -> syn::Result<()> {
    struct Recursion<'a> {
        name: &'a Ident,
        reference: Option<Span>,
    }

    impl<'ast> Visit<'ast> for Recursion<'_> {
        fn visit_type_path(&mut self, ty: &'ast syn::TypePath) {
            // The receiver's type does not determine the projection's type.
            if ty.qself.is_some() {
                return;
            }
            let path = &ty.path;
            if path.leading_colon.is_none() {
                let last = &path.segments.last().expect("type path").ident;
                let recursive = match path.segments.len() {
                    1 => last == "Self" || last == self.name,
                    2 => path.segments[0].ident == "self" && last == self.name,
                    _ => false,
                };
                if recursive {
                    self.reference = Some(last.span());
                    return;
                }
            }
            visit::visit_type_path(self, ty);
        }
    }

    let mut recursion = Recursion {
        name,
        reference: None,
    };
    recursion.visit_type(ty);
    if let Some(span) = recursion.reference {
        return Err(syn::Error::new(
            span,
            "recursive value types are not supported",
        ));
    }
    Ok(())
}
