use kirin::prelude::*;
use kirin_arith::{Arith, ArithType, ArithValue};
use kirin_bool::BoolType;
use kirin_constant::{Constant, Joined};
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

/// A type that is either numeric or boolean, for constants of both.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum ScalarType {
    Arith(ArithType),
    Bool(BoolType),
}

impl std::fmt::Display for ScalarType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Arith(ty) => ty.fmt(f),
            Self::Bool(ty) => ty.fmt(f),
        }
    }
}

impl Placeholder for ScalarType {
    fn placeholder() -> Self {
        Self::Arith(ArithType::placeholder())
    }
}

impl DirectlyParsable for ScalarType {}
impl PrettyPrintViaDisplay for ScalarType {}

impl<'t> HasParser<'t> for ScalarType {
    type Output = Self;

    fn parser<I>() -> BoxedParser<'t, I, Self::Output>
    where
        I: TokenInput<'t>,
    {
        ArithType::parser()
            .map(Self::Arith)
            .or(BoolType::parser().map(Self::Bool))
            .boxed()
    }
}

impl Typeof<ScalarType> for ArithValue {
    fn type_of(&self) -> ScalarType {
        ScalarType::Arith(Typeof::<ArithType>::type_of(self))
    }
}

impl Typeof<ScalarType> for bool {
    fn type_of(&self) -> ScalarType {
        ScalarType::Bool(BoolType)
    }
}

/// Language with one constant statement for numeric and boolean values.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = ScalarType, crate = kirin::ir)]
#[chumsky(crate = kirin::parsers)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum JoinedConstantLanguage {
    #[chumsky(format = "fn {:name}{sig} {body:callable}")]
    Function {
        body: CFG,
        sig: Signature<ScalarType>,
    },
    #[wraps]
    Constant(Constant<Joined<ArithValue, bool>, ScalarType>),
    #[wraps]
    Return(Return<ScalarType>),
}

#[test]
fn one_joined_constant_statement_holds_numeric_and_boolean_constants() {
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
    roundtrip::assert_program_roundtrip::<JoinedConstantLanguage>(input);
}

#[test]
fn a_joined_constant_has_the_type_of_its_value() {
    let number: Joined<ArithValue, bool> = Joined::Left(ArithValue::I64(42));
    let flag: Joined<ArithValue, bool> = Joined::Right(false);
    assert_eq!(
        Typeof::<ScalarType>::type_of(&number),
        ScalarType::Arith(ArithType::I64)
    );
    assert_eq!(
        Typeof::<ScalarType>::type_of(&flag),
        ScalarType::Bool(BoolType)
    );
    assert_eq!(number.to_string(), "42");
    assert_eq!(flag.to_string(), "false");
}
