use kirin::parsers::chumsky::prelude::*;
use kirin::parsers::{BoxedParser, HasParser, TokenInput};
use kirin::prelude::parse_ast;
use kirin_array::{ArrayRefType, ArrayType};
use kirin_test_types::{RankedType, SimpleType};

#[test]
fn ranked_types_roundtrip_without_an_interpreter() {
    let ty = parse_ast::<ArrayType<SimpleType>>("array<?x4xi64>")
        .unwrap()
        .into_root();
    assert_eq!(ty.shape(), &[None, Some(4)]);
    assert_eq!(ty.element(), &SimpleType::I64);
    assert_eq!(ty.to_string(), "array<?x4xi64>");
    let reference = parse_ast::<ArrayRefType<SimpleType>>("array_ref<?x4xi64>")
        .unwrap()
        .into_root();
    assert_eq!(reference.contents(), &ty);
    assert_eq!(reference.to_string(), "array_ref<?x4xi64>");
}

#[test]
fn invalid_dimensions_are_rejected() {
    for source in ["array<-1xi64>", "array<4x>", "array<?i64>"] {
        assert!(
            parse_ast::<ArrayType<SimpleType>>(source).is_err(),
            "{source}"
        );
    }
}

#[test]
fn a_language_type_nests_arrays() {
    for source in [
        "array<2xarray<?xi64>>",
        "array<array_ref<3xbool>>",
        "array_ref<?x2xarray<0xi64>>",
    ] {
        let ty = parse_ast::<RankedType>(source).unwrap().into_root();
        assert_eq!(ty.to_string(), source);
    }
    let RankedType::Array(outer) = parse_ast::<RankedType>("array<2xarray<?xi64>>")
        .unwrap()
        .into_root()
    else {
        panic!("expected an array type");
    };
    assert_eq!(outer.shape(), &[Some(2)]);
    assert_eq!(
        outer.element(),
        &RankedType::Array(ArrayType::new(RankedType::I64, [None]))
    );
}

/// A shaped type outside this crate reuses the ranked parser under its own name.
#[derive(Debug, Clone, PartialEq)]
struct Tensor(ArrayType<SimpleType>);

impl<'t> HasParser<'t> for Tensor {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        ArrayType::ranked_parser("tensor", SimpleType::parser())
            .map(Tensor)
            .boxed()
    }
}

#[test]
fn other_shaped_types_reuse_the_ranked_parser() {
    let Tensor(ty) = parse_ast::<Tensor>("tensor<4x?xf32>").unwrap().into_root();
    assert_eq!(ty.shape(), &[Some(4), None]);
    assert_eq!(ty.element(), &SimpleType::F32);
    assert!(parse_ast::<Tensor>("array<4xf32>").is_err());
}
