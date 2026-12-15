//! Distinguish the logical operand/result list from its concrete Rust storage.
use crate::ir::KirinFieldOptions;
use crate::misc::is_type;
use proc_macro2::TokenStream;
use quote::quote;
use syn::visit::Visit;
use syn::{GenericArgument, PathArguments, Type};

use super::{Collection, FieldCategory};

/// A non-Vec structural list. ASTs keep the existing list syntax. The IR
/// retains the declared type, including path qualification and const lengths.
#[derive(Clone, Debug)]
pub struct SsaStorage {
    pub ty: Type,
    pub shape: StorageShape,
}

#[derive(Clone, Debug)]
pub enum StorageShape {
    Slice,
    Inline,
    Array(syn::Expr),
    BoxedArray(syn::Expr),
    BoxedSingle,
}

type Classified = (FieldCategory, Collection, Option<Box<SsaStorage>>);

impl SsaStorage {
    pub fn fixed_len(&self) -> Option<TokenStream> {
        match &self.shape {
            StorageShape::Slice | StorageShape::Inline => None,
            StorageShape::Array(n) | StorageShape::BoxedArray(n) => Some(quote!(#n)),
            StorageShape::BoxedSingle => Some(quote!(1usize)),
        }
    }

    /// Generate a statically dispatched view, even if the type has an
    /// unrelated inherent iterator or more than one AsRef implementation.
    pub fn view(&self, field: &TokenStream, mutable: bool) -> TokenStream {
        match (&self.shape, mutable) {
            (StorageShape::BoxedSingle, true) => quote!(::core::slice::from_mut(&mut **#field)),
            (StorageShape::BoxedSingle, false) => quote!(::core::slice::from_ref(&**#field)),
            (StorageShape::BoxedArray(_), true) => quote!((&mut #field[..])),
            (StorageShape::BoxedArray(_), false) => quote!((&#field[..])),
            (_, true) => quote!(::core::convert::AsMut::<[_]>::as_mut(#field)),
            (_, false) => quote!(::core::convert::AsRef::<[_]>::as_ref(#field)),
        }
    }

    /// Return the role and optional physical storage of a structural list.
    /// Existing bare, Vec and Option fields keep their original classification.
    pub(crate) fn classify(
        ty: &Type,
        attrs: &KirinFieldOptions,
    ) -> darling::Result<Option<Classified>> {
        let role = match (attrs.operands, attrs.results) {
            (true, true) => {
                return Err(darling::Error::custom(
                    "choose only one of #[kirin(operands)] and #[kirin(results)]",
                )
                .with_span(ty));
            }
            (true, _) => Some(FieldCategory::Argument),
            (_, true) => Some(FieldCategory::Result),
            _ => None,
        };
        let mut visible = Visible::default();
        visible.visit_type(ty);
        if visible.operands && (visible.results || attrs.results)
            || visible.results && attrs.operands
        {
            return Err(
                darling::Error::custom("conflicting SSA operand and result roles").with_span(ty),
            );
        }

        for (item, category) in [
            ("SSAValue", FieldCategory::Argument),
            ("ResultValue", FieldCategory::Result),
        ] {
            if let Some(collection) = Collection::from_type(ty, item)
                && (matches!(collection, Collection::Single) || sole_type(ty).is_some())
            {
                return Ok(Some((category, collection, None)));
            }

            let shape = match ty {
                Type::Array(array) if is_type(&array.elem, item) => {
                    StorageShape::Array(array.len.clone())
                }
                _ if is_type(ty, "SmallVec")
                    && matches!(sole_type(ty), Some(Type::Array(array)) if is_type(&array.elem, item)) =>
                {
                    StorageShape::Inline
                }
                _ if is_type(ty, "Box") => match sole_type(ty) {
                    Some(Type::Slice(slice)) if is_type(&slice.elem, item) => StorageShape::Slice,
                    Some(Type::Array(array)) if is_type(&array.elem, item) => {
                        StorageShape::BoxedArray(array.len.clone())
                    }
                    Some(inner) if is_type(inner, item) => StorageShape::BoxedSingle,
                    _ if role == Some(category) => StorageShape::Slice,
                    _ => continue,
                },
                _ if role == Some(category) => StorageShape::Slice,
                _ => continue,
            };
            let storage = Self {
                ty: ty.clone(),
                shape,
            };
            return Ok(Some((category, Collection::Vec, Some(Box::new(storage)))));
        }
        if visible.operands || visible.results {
            let marker = if visible.operands {
                "operands"
            } else {
                "results"
            };
            return Err(darling::Error::custom(format!(
                "unsupported SSA storage. Use Vec, an array or SmallVec, or mark a contiguous custom container with #[kirin({marker})] and implement AsRef and AsMut for its slice"
            )).with_span(ty));
        }
        Ok(None)
    }
}

fn sole_type(ty: &Type) -> Option<&Type> {
    let Type::Path(path) = ty else { return None };
    let PathArguments::AngleBracketed(args) = &path.path.segments.last()?.arguments else {
        return None;
    };
    match args.args.first()? {
        GenericArgument::Type(inner) if args.args.len() == 1 => Some(inner),
        _ => None,
    }
}

#[derive(Default)]
struct Visible {
    operands: bool,
    results: bool,
}

impl<'ast> Visit<'ast> for Visible {
    fn visit_type_path(&mut self, path: &'ast syn::TypePath) {
        if let Some(seg) = path.path.segments.last() {
            self.operands |= seg.ident == "SSAValue";
            self.results |= seg.ident == "ResultValue";
        }
        syn::visit::visit_type_path(self, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use darling::FromField;
    use syn::parse_quote;

    fn classify(field: syn::Field) -> darling::Result<Option<Classified>> {
        SsaStorage::classify(&field.ty, &KirinFieldOptions::from_field(&field)?)
    }

    #[test]
    fn unsupported_structural_fields_require_explicit_handling() {
        for (field, marker) in [
            (parse_quote!(xs: Option<Vec<SSAValue>>), "operands"),
            (parse_quote!(xs: heapless::Vec<SSAValue, 2>), "operands"),
            (
                parse_quote!(xs: VecDeque<kirin::ir::ResultValue>),
                "results",
            ),
        ] {
            let err = classify(field).unwrap_err().to_string();
            assert!(err.contains(&format!("#[kirin({marker})]")), "{err}");
        }
    }

    #[test]
    fn reject_conflicting_roles() {
        for field in [
            parse_quote!(#[kirin(operands, results)] xs: Alias),
            parse_quote!(#[kirin(results)] xs: [SSAValue; 2]),
            parse_quote!(xs: (SSAValue, ResultValue)),
        ] {
            assert!(classify(field).is_err());
        }
    }

    #[test]
    fn leave_unmarked_aliases_and_ordinary_containers_alone() {
        for field in [
            parse_quote!(xs: Alias),
            parse_quote!(xs: SmallVec<[usize; 2]>),
        ] {
            assert!(classify(field).unwrap().is_none());
        }
    }
}
