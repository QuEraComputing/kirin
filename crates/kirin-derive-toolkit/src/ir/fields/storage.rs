//! Distinguish the logical operand/result list from its concrete Rust storage.
use crate::ir::KirinFieldOptions;
use crate::misc::is_type;
use proc_macro2::TokenStream;
use quote::quote;
use syn::{GenericArgument, PathArguments, Type};

use super::{Collection, FieldCategory};

/// A non-Vec structural list, held in [`Collection::Storage`]. ASTs keep the
/// existing list syntax. The IR retains the declared type, including path
/// qualification and const lengths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SsaStorage {
    pub ty: Type,
    pub shape: StorageShape,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageShape {
    /// A contiguous container viewed through `AsRef<[V]>`/`AsMut<[V]>`.
    Slice,
    /// `SmallVec<[V; N]>`; the inline capacity is not the length.
    Inline,
    Array(syn::Expr),
    BoxedArray(syn::Expr),
    BoxedSingle,
    /// A marked `Box<C>`; the slice view goes through `C`.
    BoxedCustom(Type),
}

impl SsaStorage {
    /// The number of entries the type fixes, as an expression.
    pub fn fixed_len(&self) -> Option<TokenStream> {
        match &self.shape {
            StorageShape::Slice | StorageShape::Inline | StorageShape::BoxedCustom(_) => None,
            StorageShape::Array(n) | StorageShape::BoxedArray(n) => Some(quote!(#n)),
            StorageShape::BoxedSingle => Some(quote!(1usize)),
        }
    }

    /// The number of entries the type fixes, when the derive can read it.
    /// A const parameter or path length is only known after expansion.
    pub fn fixed_count(&self) -> Option<usize> {
        match &self.shape {
            StorageShape::Array(n) | StorageShape::BoxedArray(n) => match n {
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Int(n),
                    ..
                }) => n.base10_parse().ok(),
                _ => None,
            },
            StorageShape::BoxedSingle => Some(1),
            _ => None,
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
            (StorageShape::BoxedCustom(_), true) => {
                quote!(::core::convert::AsMut::<[_]>::as_mut(&mut **#field))
            }
            (StorageShape::BoxedCustom(_), false) => {
                quote!(::core::convert::AsRef::<[_]>::as_ref(&**#field))
            }
            (_, true) => quote!(::core::convert::AsMut::<[_]>::as_mut(#field)),
            (_, false) => quote!(::core::convert::AsRef::<[_]>::as_ref(#field)),
        }
    }

    /// Return the role and collection of a structural list.
    /// Existing bare, Vec and Option fields keep their original classification.
    pub(crate) fn classify(
        ty: &Type,
        attrs: &KirinFieldOptions,
    ) -> darling::Result<Option<(FieldCategory, Collection)>> {
        let role = match (attrs.arguments, attrs.results, attrs.value) {
            (false, false, false) => None,
            (true, false, false) => Some(FieldCategory::Argument),
            (false, true, false) => Some(FieldCategory::Result),
            (false, false, true) => return Ok(None),
            _ => {
                return Err(darling::Error::custom(
                    "choose only one of #[kirin(arguments)], #[kirin(results)] and #[kirin(value)]",
                )
                .with_span(ty));
            }
        };
        let (arguments, results) = direct_entries(ty);
        if arguments && (results || attrs.results) || results && attrs.arguments {
            return Err(
                darling::Error::custom("conflicting SSA argument and result roles").with_span(ty),
            );
        }

        for (item, category) in [
            ("SSAValue", FieldCategory::Argument),
            ("ResultValue", FieldCategory::Result),
        ] {
            if let Some(collection) = Collection::from_type(ty, item)
                && (matches!(collection, Collection::Single) || sole_type(ty).is_some())
            {
                return Ok(Some((category, collection)));
            }

            let marked = role == Some(category);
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
                    Some(inner) if marked => StorageShape::BoxedCustom(inner.clone()),
                    _ if marked => StorageShape::Slice,
                    _ => continue,
                },
                _ if marked => StorageShape::Slice,
                _ => continue,
            };
            let storage = Self {
                ty: ty.clone(),
                shape,
            };
            return Ok(Some((category, Collection::Storage(Box::new(storage)))));
        }
        if arguments || results {
            let marker = if arguments { "arguments" } else { "results" };
            return Err(darling::Error::custom(format!(
                "unsupported SSA storage. Use Vec, an array or SmallVec, or mark a contiguous \
                 custom container with #[kirin({marker})] and implement AsRef and AsMut for its \
                 slice. If the field holds SSA ids as plain data rather than IR {marker}, mark \
                 it #[kirin(value)]"
            ))
            .with_span(ty));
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

/// Whether the outermost container holds `SSAValue`s or `ResultValue`s as
/// direct elements. Deeper nesting is left to the field's own type.
fn direct_entries(ty: &Type) -> (bool, bool) {
    let elems: Vec<&Type> = match ty {
        Type::Array(array) => vec![&array.elem],
        Type::Slice(slice) => vec![&slice.elem],
        Type::Tuple(tuple) => tuple.elems.iter().collect(),
        Type::Paren(inner) => return direct_entries(&inner.elem),
        Type::Group(inner) => return direct_entries(&inner.elem),
        Type::Path(path) => match path.path.segments.last().map(|s| &s.arguments) {
            Some(PathArguments::AngleBracketed(args)) => args
                .args
                .iter()
                .filter_map(|arg| match arg {
                    GenericArgument::Type(ty) => Some(ty),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let has = |name: &str| elems.iter().any(|elem| is_type(elem, name));
    (has("SSAValue"), has("ResultValue"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use darling::FromField;
    use syn::parse_quote;

    fn classify(field: syn::Field) -> darling::Result<Option<(FieldCategory, Collection)>> {
        SsaStorage::classify(&field.ty, &KirinFieldOptions::from_field(&field)?)
    }

    fn storage(field: syn::Field) -> SsaStorage {
        match classify(field).unwrap() {
            Some((_, Collection::Storage(storage))) => *storage,
            other => panic!("expected storage, got {other:?}"),
        }
    }

    #[test]
    fn unsupported_structural_fields_require_explicit_handling() {
        for (field, marker) in [
            (parse_quote!(xs: heapless::Vec<SSAValue, 2>), "arguments"),
            (parse_quote!(xs: PhantomData<SSAValue>), "arguments"),
            (
                parse_quote!(xs: VecDeque<kirin::ir::ResultValue>),
                "results",
            ),
        ] {
            let err = classify(field).unwrap_err().to_string();
            assert!(err.contains(&format!("#[kirin({marker})]")), "{err}");
            assert!(err.contains("#[kirin(value)]"), "{err}");
        }
    }

    #[test]
    fn reject_conflicting_roles() {
        for field in [
            parse_quote!(#[kirin(arguments, results)] xs: Alias),
            parse_quote!(#[kirin(arguments, value)] xs: Alias),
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
            parse_quote!(xs: Option<Vec<SSAValue>>),
            parse_quote!(xs: HashMap<u32, Vec<ResultValue>>),
            parse_quote!(#[kirin(value)] xs: PhantomData<SSAValue>),
            parse_quote!(#[kirin(value)] xs: Vec<SSAValue>),
        ] {
            assert!(classify(field).unwrap().is_none());
        }
    }

    #[test]
    fn fixed_counts_come_from_literal_lengths() {
        for (field, count) in [
            (parse_quote!(xs: [ResultValue; 2]), Some(2)),
            (parse_quote!(xs: Box<[ResultValue; 3]>), Some(3)),
            (parse_quote!(xs: Box<ResultValue>), Some(1)),
            (parse_quote!(xs: [ResultValue; N]), None),
            (parse_quote!(xs: SmallVec<[ResultValue; 2]>), None),
        ] {
            assert_eq!(storage(field).fixed_count(), count);
        }
    }

    #[test]
    fn marked_box_views_through_its_contents() {
        let storage = storage(parse_quote!(#[kirin(arguments)] xs: Box<Inputs>));
        assert_eq!(
            storage.shape,
            StorageShape::BoxedCustom(parse_quote!(Inputs))
        );
        let view = storage.view(&quote!(xs), false).to_string();
        assert!(view.contains("as_ref (& * * xs)"), "{view}");
    }
}
