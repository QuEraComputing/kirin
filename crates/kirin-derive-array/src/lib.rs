use proc_macro::TokenStream;
use quote::{quote, quote_spanned};
use syn::{Data, DeriveInput, Error, Fields, Path, Type, parse_macro_input, spanned::Spanned};

#[cfg(test)]
mod tests;

/// Derive the CPU factory mapping for an array element type enum.
/// Specify `#[array(value = Value)]` on the enum and `#[array(native = T)]`
/// on variants that use native buffers. Other variants use value buffers.
#[proc_macro_derive(ArrayElementType, attributes(array))]
pub fn derive_array_element_type(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(&input)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand(input: &DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let Data::Enum(data) = &input.data else {
        return Err(Error::new_spanned(
            &input.ident,
            "ArrayElementType requires an enum",
        ));
    };
    let mut value = None::<Type>;
    let mut runtime = None::<Path>;
    for attr in input
        .attrs
        .iter()
        .filter(|attr| attr.path().is_ident("array"))
    {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("value") {
                if value.is_some() {
                    return Err(meta.error("duplicate array value type"));
                }
                value = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("crate") {
                if runtime.is_some() {
                    return Err(meta.error("duplicate array crate path"));
                }
                runtime = Some(meta.value()?.parse()?);
            } else {
                return Err(meta.error("expected `value` or `crate` on the enum"));
            }
            Ok(())
        })?;
    }
    let value = value
        .ok_or_else(|| Error::new_spanned(&input.ident, "expected #[array(value = Value)]"))?;
    let runtime = runtime.unwrap_or_else(|| syn::parse_quote!(::kirin_array));
    let interpreter = quote!(#runtime::interpreter);
    let mut arms = Vec::new();
    for variant in &data.variants {
        if let Some(attr) = variant
            .fields
            .iter()
            .flat_map(|field| &field.attrs)
            .find(|attr| attr.path().is_ident("array"))
        {
            return Err(Error::new_spanned(
                attr,
                "put `#[array(native = T)]` on the variant",
            ));
        }
        let mut native = None::<Type>;
        for attr in variant
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("array"))
        {
            attr.parse_nested_meta(|meta| {
                if !meta.path.is_ident("native") {
                    return Err(meta.error("expected `native` on the variant"));
                }
                if native.is_some() {
                    return Err(meta.error("duplicate native array element type"));
                }
                native = Some(meta.value()?.parse()?);
                Ok(())
            })?;
        }
        let name = &variant.ident;
        let fields = match &variant.fields {
            Fields::Unit => quote!(),
            Fields::Unnamed(_) => quote!((..)),
            Fields::Named(_) => quote!({ .. }),
        };
        let factory = if let Some(native) = native {
            quote_spanned! {native.span()=>
                ::core::option::Option::Some(#interpreter::ArrayStorage::typed_factory::<#native>())
            }
        } else {
            quote!(::core::option::Option::None)
        };
        arms.push(quote!(Self::#name #fields => #factory));
    }

    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    Ok(quote! {
        #[automatically_derived]
        impl #impl_generics #interpreter::ArrayElementType<#value> for #name #ty_generics #where_clause {
            fn typed_factory(&self) -> ::core::option::Option<#interpreter::ArrayFactory<#value, Self>> {
                match *self {
                    #(#arms,)*
                }
            }
        }
    })
}
