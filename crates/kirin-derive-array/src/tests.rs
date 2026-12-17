use syn::{ItemImpl, parse_quote};

use super::expand;

#[test]
fn accepts_generics_and_non_path_native_types() {
    let input = parse_quote! {
        #[array(value = Value<'a>, crate = runtime)]
        enum Element<'a> {
            #[array(native = &'a str)]
            String(std::marker::PhantomData<&'a str>),
            #[array(native = [u8; 16])]
            Bytes,
            Any { open: bool },
        }
    };
    let output = syn::parse2::<ItemImpl>(expand(&input).unwrap()).unwrap();
    let expected: ItemImpl = parse_quote! {
        #[automatically_derived]
        impl<'a> runtime::interpreter::ArrayElementType<Value<'a>> for Element<'a> {
            fn typed_factory(&self) -> ::core::option::Option<runtime::interpreter::ArrayFactory<Value<'a>, Self>> {
                match *self {
                    Self::String(..) => ::core::option::Option::Some(runtime::interpreter::ArrayStorage::typed_factory::<&'a str>()),
                    Self::Bytes => ::core::option::Option::Some(runtime::interpreter::ArrayStorage::typed_factory::<[u8; 16]>()),
                    Self::Any { .. } => ::core::option::Option::None,
                }
            }
        }
    };
    assert_eq!(output, expected);
}

#[test]
fn rejects_misplaced_or_duplicate_attributes() {
    for (input, expected) in [
        (
            parse_quote!(
                enum Element {
                    I64,
                }
            ),
            "expected #[array(value = Value)]",
        ),
        (
            parse_quote!(
                #[array(value = Value)]
                struct Element;
            ),
            "ArrayElementType requires an enum",
        ),
        (
            parse_quote!(
                #[array(value = Value, native = i64)]
                enum Element {
                    I64,
                }
            ),
            "expected `value` or `crate` on the enum",
        ),
        (
            parse_quote!(
                #[array(value = Value)]
                enum Element {
                    #[array(native = i64, native = i32)]
                    I64,
                }
            ),
            "duplicate native array element type",
        ),
        (
            parse_quote!(
                #[array(value = Value)]
                enum Element {
                    I64(#[array(native = i64)] i64),
                }
            ),
            "put `#[array(native = T)]` on the variant",
        ),
    ] {
        assert_eq!(expand(&input).unwrap_err().to_string(), expected);
    }
}
