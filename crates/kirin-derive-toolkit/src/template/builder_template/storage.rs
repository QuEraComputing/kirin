use crate::ir::fields::{SsaStorage, StorageShape};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};

/// Fixed-size result lists get their arity from the declared type. A growing
/// container takes a count and collects each fresh SSA slot in field order.
pub(super) fn build_results(
    storage: &SsaStorage,
    name: &syn::Ident,
    statement: &syn::Ident,
    ssa_ty: &syn::Expr,
    crate_path: &syn::Path,
) -> TokenStream {
    let ty = &storage.ty;
    let count = storage.fixed_len().unwrap_or_else(|| {
        let count = format_ident!("{}_count", name);
        quote!(#count)
    });
    let create = quote! {
        |__i| ResultValue::from(stage.ssa()
            .kind(#crate_path::BuilderSSAKind::Result(#statement, __result_index + __i))
            .ty(Lang::Type::from(#ssa_ty))
            .new())
    };
    let init = match &storage.shape {
        StorageShape::Array(_) => quote!(::core::array::from_fn(#create)),
        StorageShape::BoxedArray(_) => {
            quote!(::std::boxed::Box::new(::core::array::from_fn(#create)))
        }
        StorageShape::BoxedSingle => quote!(::std::boxed::Box::new((#create)(0usize))),
        StorageShape::BoxedCustom(inner) => {
            quote!(::std::boxed::Box::new((0..#count).map(#create).collect::<#inner>()))
        }
        StorageShape::Slice | StorageShape::Inline => quote!((0..#count).map(#create).collect()),
    };
    quote! {
        let #name: #ty = #init;
        __result_index += #count;
    }
}
