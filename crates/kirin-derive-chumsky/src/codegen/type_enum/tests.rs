//! Tests for type enum detection and code generation.

use super::generate::to_kebab_case;
use super::{GenerateTypeEnum, is_type_enum};
use crate::input::{parse_derive_input, parse_pretty_derive_input};
use kirin_test_utils::rustfmt;

fn generate_type_enum_code(input: syn::DeriveInput) -> String {
    let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
    assert!(is_type_enum(&ir_input), "Expected type enum detection");
    let tokens = GenerateTypeEnum::generate(&ir_input);
    rustfmt(tokens.to_string())
}

fn generate_type_enum_pretty_print_code(input: syn::DeriveInput) -> String {
    let ir_input = parse_pretty_derive_input(&input).expect("Failed to parse derive input");
    assert!(is_type_enum(&ir_input), "Expected type enum detection");
    let tokens = GenerateTypeEnum::generate_pretty_print_via_display(&ir_input);
    rustfmt(tokens.to_string())
}

#[test]
fn test_type_enum_display_and_parser() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[derive(Clone)]
        enum ArithType {
            #[chumsky(format = "i8")]
            I8,
            #[chumsky(format = "i16")]
            I16,
            #[chumsky(format = "i32")]
            I32,
            #[chumsky(format = "i64")]
            I64,
            #[chumsky(format = "f32")]
            F32,
            #[chumsky(format = "f64")]
            F64,
        }
    };
    insta::assert_snapshot!(generate_type_enum_code(input));
}

#[test]
fn test_type_enum_pretty_print_via_display() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[derive(Clone)]
        enum ArithType {
            #[chumsky(format = "i8")]
            I8,
            #[chumsky(format = "i32")]
            I32,
            #[chumsky(format = "f64")]
            F64,
        }
    };
    insta::assert_snapshot!(generate_type_enum_pretty_print_code(input));
}

#[test]
fn test_not_type_enum_with_fields() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        #[chumsky(format = "$ret {value}")]
        struct Return {
            value: Value,
        }
    };
    let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
    assert!(!is_type_enum(&ir_input), "Struct should not be a type enum");
}

#[test]
fn test_not_type_enum_with_wraps() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum MyLanguage {
            #[wraps]
            #[chumsky(format = "arith")]
            Arith(ArithOps),
        }
    };
    let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
    assert!(
        !is_type_enum(&ir_input),
        "Enum with #[wraps] should not be a type enum"
    );
}

#[test]
fn test_kebab_case() {
    assert_eq!(to_kebab_case("ArithType"), "arith-type");
    assert_eq!(to_kebab_case("SimpleType"), "simple-type");
    assert_eq!(to_kebab_case("ABC"), "a-b-c");
}

fn is_type_enum_input(input: syn::DeriveInput) -> bool {
    let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
    is_type_enum(&ir_input)
}

#[test]
fn test_type_enum_with_fields_and_multi_token_formats() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[derive(Clone)]
        enum Shape {
            #[chumsky(format = "unit")]
            Unit,
            #[chumsky(format = "Boxed[[none]]")]
            BoxedNone,
            #[chumsky(format = "Boxed[[{0}]]")]
            Boxed(Inner),
            #[chumsky(format = "Pair[[{0}, {1}]]")]
            Pair(Inner, Inner),
            #[chumsky(format = "Named{{ {first} -> {second} }}")]
            Named { first: Inner, second: Inner },
        }
    };
    insta::assert_snapshot!(generate_type_enum_code(input));
}

#[test]
fn test_type_enum_with_fields_pretty_print_via_display() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[derive(Clone)]
        enum Shape<T> {
            #[chumsky(format = "unit")]
            Unit,
            #[chumsky(format = "Boxed[[{0}]]")]
            Boxed(T),
        }
    };
    insta::assert_snapshot!(generate_type_enum_pretty_print_code(input));
}

#[test]
fn test_type_enum_angle_bracket_display() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[derive(Clone)]
        enum Angle {
            #[chumsky(format = "<none>")]
            None,
            #[chumsky(format = "<{0}>")]
            One(Inner),
            #[chumsky(format = "<{0}, {1}>")]
            Pair(Inner, Inner),
        }
    };
    insta::assert_snapshot!(generate_type_enum_code(input));
}

#[test]
fn test_type_enum_trailing_optional_section() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[derive(Clone)]
        enum Grid {
            #[chumsky(format = "Grid[{0}, {1}, {2}]")]
            Dims(Index, Index, Index),
        }
    };
    insta::assert_snapshot!(generate_type_enum_code(input));
}

#[test]
fn test_not_type_enum_with_ir_fields() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum Ops {
            #[chumsky(format = "Boxed[[{0}]]")]
            Boxed(SSAValue),
        }
    };
    assert!(
        !is_type_enum_input(input),
        "SSA fields are not plain values"
    );

    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum Ops {
            #[chumsky(format = "{res:type}")]
            Make { res: ResultValue },
        }
    };
    assert!(
        !is_type_enum_input(input),
        "result fields are not plain values"
    );

    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum Ops {
            #[chumsky(format = "run {body}")]
            Run { body: Block },
        }
    };
    assert!(!is_type_enum_input(input), "blocks are not plain values");
}

#[test]
fn test_not_type_enum_with_unsupported_formats() {
    let input: syn::DeriveInput = syn::parse_quote! {
        enum Ops {
            #[chumsky(format = "$boxed {0}")]
            Boxed(Inner),
        }
    };
    assert!(!is_type_enum_input(input), "keywords make a statement");

    let input: syn::DeriveInput = syn::parse_quote! {
        enum Shape {
            #[chumsky(format = "Pair[[{0}]]")]
            Pair(Inner, Inner),
        }
    };
    assert!(
        !is_type_enum_input(input),
        "every field must be interpolated"
    );

    let input: syn::DeriveInput = syn::parse_quote! {
        enum Shape {
            #[chumsky(format = "Pair[[{0}, {0}]]")]
            Pair(Inner),
        }
    };
    assert!(!is_type_enum_input(input), "a field is interpolated once");

    let input: syn::DeriveInput = syn::parse_quote! {
        enum Shape {
            #[chumsky(format = "[{0}] after")]
            Leading(Inner),
        }
    };
    assert!(
        !is_type_enum_input(input),
        "optional sections must be trailing"
    );

    let input: syn::DeriveInput = syn::parse_quote! {
        enum Shape {
            #[chumsky(format = "Grid[{0}]")]
            Grid(Inner),
        }
    };
    assert!(
        is_type_enum_input(input),
        "a trailing optional section is a type enum"
    );
}

#[test]
fn test_unreadable_format_text_is_reported() {
    let input: syn::DeriveInput = syn::parse_quote! {
        enum Pointer {
            #[chumsky(format = "ptr~{0}")]
            Ptr(Inner),
        }
    };
    let ir_input = parse_derive_input(&input).expect("Failed to parse derive input");
    assert!(is_type_enum(&ir_input), "Expected type enum detection");
    let output = GenerateTypeEnum::generate(&ir_input).to_string();
    assert!(
        output.contains("the format of `Ptr` contains text the lexer can't read"),
        "{output}"
    );
    assert!(!output.contains("Unexpected token"), "{output}");
}

#[test]
fn test_newtype_variants_default_to_their_field() {
    let input: syn::DeriveInput = syn::parse_quote! {
        enum Scalar {
            Int(i64),
            #[chumsky(format = "flag {0}")]
            Flag(bool),
        }
    };
    assert!(
        is_type_enum_input(input),
        "a single unnamed field defaults to {{0}}"
    );

    let input: syn::DeriveInput = syn::parse_quote! {
        enum Scalar {
            Int { value: i64 },
        }
    };
    assert!(!is_type_enum_input(input), "a named field needs a format");

    let input: syn::DeriveInput = syn::parse_quote! {
        enum Scalar {
            Pair(i64, i64),
        }
    };
    assert!(!is_type_enum_input(input), "two fields need a format");

    let input: syn::DeriveInput = syn::parse_quote! {
        enum Scalar {
            #[chumsky(format = "unit")]
            Unit,
            Bare,
        }
    };
    assert!(!is_type_enum_input(input), "a unit variant needs a format");
}

#[test]
fn test_value_enum_ties_keep_declaration_order_and_field_labels() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[derive(Clone)]
        enum Marker {
            Labelled(Label),
            #[chumsky(format = "tag")]
            Bare,
            #[chumsky(format = "tag[[{0}]]")]
            Sized(Size),
        }
    };
    insta::assert_snapshot!(generate_type_enum_code(input));
}

#[test]
fn test_generic_type_enum_with_fields() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[derive(Clone, PartialEq)]
        enum Slot<T> {
            #[chumsky(format = "empty")]
            Empty,
            #[chumsky(format = "Slot[[{0}]]")]
            Filled(T),
        }
    };
    insta::assert_snapshot!(generate_type_enum_code(input));
}

#[test]
fn test_not_type_enum_with_explicit_ir_type() {
    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum Decls {
            #[chumsky(format = "barrier {n}")]
            Barrier { n: i64 },
        }
    };
    assert!(
        !is_type_enum_input(input.clone()),
        "a dialect of value fields is not a type enum"
    );
    let ir_input = parse_pretty_derive_input(&input).expect("Failed to parse derive input");
    assert!(
        !is_type_enum(&ir_input),
        "the printer derive agrees with the parser derive"
    );

    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(crate = kirin_ir, type = SimpleType)]
        enum Decls {
            #[chumsky(format = "nop")]
            Nop,
        }
    };
    assert!(
        !is_type_enum_input(input),
        "`type` is found among other `#[kirin]` options"
    );

    let input: syn::DeriveInput = syn::parse_quote! {
        #[kirin(type = SimpleType)]
        enum Language {
            Arith(ArithOps),
            Cf(CfOps),
        }
    };
    assert!(
        !is_type_enum_input(input),
        "a language missing `#[wraps]` does not default its variants to `{{0}}`"
    );
}
