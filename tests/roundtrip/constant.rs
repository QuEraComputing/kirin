use kirin::prelude::*;
use kirin_arith::{Arith, ArithType, ArithValue};
use kirin_bool::BoolType;
use kirin_constant::{Constant, Either};
use kirin_function::Return;
use kirin_test_utils::roundtrip;

/// Language with inlined Constant variant (inlined to test the format-derived
/// parser path for generic value types with `#[kirin(into)]` + `#[kirin(type = ...)]`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = ArithType, crate = kirin::ir)]
#[chumsky(crate = kirin::parsers)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum ConstantLanguage {
    #[chumsky(format = "fn {:name}{sig} {body:callable}")]
    Function {
        body: CFG,
        sig: Signature<ArithType>,
    },
    #[kirin(constant, pure)]
    #[chumsky(format = "$constant {value} -> {result:type}")]
    Constant {
        #[kirin(into)]
        value: ArithValue,
        #[kirin(type = value.type_of())]
        result: ResultValue,
    },
    #[wraps]
    Arith(Arith<ArithType>),
    #[wraps]
    Return(Return<ArithType>),
}

#[test]
fn test_constant_i64() {
    let input = r#"
stage @test fn @main() -> i64;

specialize @test fn @main() -> i64 cfg {
  ^entry() {
    %x = constant 42 -> i64;
    ret %x;
  }
}
"#;
    roundtrip::assert_program_roundtrip::<ConstantLanguage>(input);
}

#[test]
fn test_constant_f64() {
    let input = r#"
stage @test fn @main() -> f64;

specialize @test fn @main() -> f64 cfg {
  ^entry() {
    %x = constant 3.14 -> f64;
    ret %x;
  }
}
"#;
    roundtrip::assert_program_roundtrip::<ConstantLanguage>(input);
}

#[test]
fn test_constant_with_arithmetic() {
    let input = r#"
stage @test fn @main() -> i64;

specialize @test fn @main() -> i64 cfg {
  ^entry() {
    %a = constant 10 -> i64;
    %b = constant 20 -> i64;
    %sum = add %a, %b -> i64;
    ret %sum;
  }
}
"#;
    roundtrip::assert_program_roundtrip::<ConstantLanguage>(input);
}

type ScalarType = Either<ArithType, BoolType>;
type ScalarValue = Either<ArithValue, bool>;

/// Language with one constant statement for numeric and boolean values.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = ScalarType, crate = kirin::ir)]
#[chumsky(crate = kirin::parsers)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum EitherConstantLanguage {
    #[chumsky(format = "fn {:name}{sig} {body:callable}")]
    Function {
        body: CFG,
        sig: Signature<ScalarType>,
    },
    #[wraps]
    Constant(Constant<ScalarValue, ScalarType>),
    #[wraps]
    Return(Return<ScalarType>),
}

#[test]
fn one_either_constant_statement_holds_numeric_and_boolean_constants() {
    let input = r#"
stage @test fn @main() -> bool;

specialize @test fn @main() -> bool cfg {
  ^entry() {
    %n = constant 42 -> i64;
    %x = constant 0.5 -> f64;
    %flag = constant true -> bool;
    ret %flag;
  }
}
"#;
    roundtrip::assert_program_roundtrip::<EitherConstantLanguage>(input);
}

#[test]
fn an_either_constant_has_the_type_of_its_value() {
    let number: ScalarValue = Either::Left(ArithValue::I64(42));
    let flag: ScalarValue = Either::Right(false);
    assert_eq!(
        Typeof::<ScalarType>::type_of(&number),
        Either::Left(ArithType::I64)
    );
    assert_eq!(
        Typeof::<ScalarType>::type_of(&flag),
        Either::Right(BoolType)
    );
    assert_eq!(number.to_string(), "42");
    assert_eq!(flag.to_string(), "false");
}
