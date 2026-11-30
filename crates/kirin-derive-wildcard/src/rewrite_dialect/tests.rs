use kirin_test_utils::rustfmt;

use super::expand;

/// The formatted expansion of `#[derive(RewriteDialect)]` on `input`.
fn generate(input: syn::DeriveInput) -> String {
    let tokens = expand(&input).expect("the derive expands");
    rustfmt(tokens.to_string())
}

#[test]
fn derive_a_leaf_enum() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = UnitType)]
        pub enum Ops {
            Neg { x: SSAValue, result: ResultValue },
            Scale { x: SSAValue, factor: i64, result: ResultValue },
            Pack { xs: Vec<SSAValue>, result: ResultValue },
            Global { name: Symbol, result: ResultValue },
            Maybe { name: Option<Symbol>, x: Option<SSAValue> },
            Names { names: Vec<Symbol> },
        }
    };
    insta::assert_snapshot!(generate(input));
}

#[test]
fn derive_a_struct() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = UnitType)]
        pub struct Constant {
            value: i64,
            result: ResultValue,
        }
    };
    insta::assert_snapshot!(generate(input));
}

#[test]
fn derive_a_wrapper_struct() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = UnitType)]
        #[wraps]
        pub struct Wrapped(Ops);
    };
    insta::assert_snapshot!(generate(input));
}

#[test]
fn derive_an_enum_mixing_wrappers_and_operations() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = UnitType)]
        pub enum Language {
            #[wraps]
            Ops(Ops),
            Tagged {
                #[wraps]
                inner: Constant,
                tag: u8,
            },
            Nop,
        }
    };
    insta::assert_snapshot!(generate(input));
}

#[test]
fn derive_a_generic_wrapper_enum() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = T)]
        #[wraps]
        pub enum Language<T: CompileTimeValue> {
            Arith(Arith<T>),
            Constant(Constant<T>),
        }
    };
    insta::assert_snapshot!(generate(input));
}

#[test]
fn derive_skips_hidden_variants() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = T)]
        pub enum Ops<T: CompileTimeValue> {
            Neg { x: SSAValue, result: ResultValue },
            #[doc(hidden)]
            __Phantom(std::marker::PhantomData<T>),
        }
    };
    insta::assert_snapshot!(generate(input));
}

#[test]
fn derive_uses_the_given_crate_path() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = UnitType)]
        #[wildcard(crate = my_wildcard)]
        pub struct Constant {
            value: i64,
        }
    };
    let code = generate(input);
    assert!(
        code.contains("impl my_wildcard::RewriteDialect for Constant"),
        "{code}"
    );
    assert!(!code.contains("kirin_wildcard"), "{code}");
}
