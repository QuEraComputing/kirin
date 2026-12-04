use kirin::prelude::parse_ast;
use kirin_array::{ArrayRefType, ArrayType};
use kirin_test_types::SimpleType;

#[test]
fn ranked_types_roundtrip_without_an_interpreter() {
    let ty = parse_ast::<ArrayType<SimpleType>>("array<?x4xi64>").unwrap();
    assert_eq!(ty.shape(), &[None, Some(4)]);
    assert_eq!(ty.element(), &SimpleType::I64);
    assert_eq!(ty.to_string(), "array<?x4xi64>");
    let reference = parse_ast::<ArrayRefType<SimpleType>>("array_ref<?x4xi64>").unwrap();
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
