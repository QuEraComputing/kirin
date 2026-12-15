use kirin::ir::{IsConstant, IsPure, TestSSAValue, Typeof};
use kirin::parsers::parse_ast;
use kirin_constant::Constant;

use crate::BoolType;

#[test]
fn bool_type_parses_and_prints_as_bool() {
    assert_eq!(parse_ast::<BoolType>("bool").unwrap(), BoolType);
    assert_eq!(BoolType.to_string(), "bool");
    assert!(parse_ast::<BoolType>("i1").is_err());
}

#[test]
fn literals_parse_as_true_and_false_and_have_type_bool() {
    assert!(*parse_ast::<bool>("true").unwrap());
    assert!(!*parse_ast::<bool>("false").unwrap());
    assert!(parse_ast::<bool>("1").is_err());
    assert_eq!(true.type_of(), BoolType);
    assert_eq!(false.type_of(), BoolType);
}

#[test]
fn a_bool_constant_is_a_pure_constant_of_type_bool() {
    let constant: Constant<bool, BoolType> = Constant {
        value: true,
        result: TestSSAValue(0).into(),
        marker: std::marker::PhantomData,
    };
    assert!(constant.is_constant());
    assert!(constant.is_pure());
    assert_eq!(constant.value.type_of(), BoolType);
}
