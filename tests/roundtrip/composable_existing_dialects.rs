use kirin::prelude::*;
use kirin_arith::{Arith, ArithType, ArithValue};
use kirin_cmp::Cmp;
use kirin_constant::Constant;
use kirin_function::{Function, Lexical, Return};
use kirin_scf::StructuredControlFlow;
use kirin_test_utils::roundtrip;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = ArithType, crate = kirin::ir)]
#[chumsky(crate = kirin::parsers)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum ComposedSourceLanguage {
    #[wraps]
    Function(Lexical<ArithType>),
    #[wraps]
    Scf(StructuredControlFlow<ArithType>),
    #[wraps]
    Constant(Constant<ArithValue, ArithType>),
    #[wraps]
    Arith(Arith<ArithType>),
    #[wraps]
    Cmp(Cmp<ArithType>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = ArithType, crate = kirin::ir)]
#[chumsky(crate = kirin::parsers)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum WrappedConstantLanguage {
    #[wraps]
    Function(Function<ArithType>),
    #[wraps]
    Constant(Constant<ArithValue, ArithType>),
    #[wraps]
    Arith(Arith<ArithType>),
    #[wraps]
    Return(Return<ArithType>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = ArithType, crate = kirin::ir)]
#[chumsky(crate = kirin::parsers)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum WrappedConstantStatementLanguage {
    #[wraps]
    Constant(Constant<ArithValue, ArithType>),
    #[wraps]
    Arith(Arith<ArithType>),
    #[wraps]
    Return(Return<ArithType>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType, crate = kirin::ir)]
#[chumsky(crate = kirin::parsers)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
enum NamespacedConstantLanguage {
    #[wraps]
    #[chumsky(format = "arith")]
    Constant(Constant<ArithValue, ArithType>),
}

#[test]
fn test_composed_source_language_roundtrip() {
    let input = r#"
stage @test fn @main(i64, i64) -> i64;

specialize @test fn @main(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %cond: i64) {
    %doubled = add %x, %x -> i64;
    %if_result = if %cond then block ^then() {
      yield %doubled;
    } else block ^else() {
      yield %x;
    } -> i64;
    %captured = constant 41 -> i64;
    %closure = lambda @adder captures(%captured) cfg {
      ^bb0(%arg: i64) {
        %sum = add %captured, %arg -> i64;
        ret %sum;
      }
    } -> i64;
    %result = call.named @adder(%x) -> i64;
    ret %result;
  }
}
"#;

    roundtrip::assert_program_roundtrip::<ComposedSourceLanguage>(input);
}

#[test]
fn test_wrapped_constant_roundtrip() {
    let input = r#"
stage @test fn @main() -> i64;

specialize @test fn @main() -> i64 cfg {
  ^entry() {
    %lhs = constant 20;
    %rhs = constant 22 -> i64;
    %sum = add %lhs, %rhs -> i64;
    ret %sum;
  }
}
"#;

    roundtrip::assert_program_roundtrip::<WrappedConstantLanguage>(input);
}

#[test]
fn test_wrapped_constant_statement_roundtrip() {
    roundtrip::assert_statement_roundtrip::<WrappedConstantStatementLanguage>(
        "%x = constant 42 -> i64",
        &[],
    );
}

#[test]
fn test_standalone_constant_statement_roundtrip() {
    for source in ["%x = constant 42", "%x = constant 42 -> i64"] {
        roundtrip::assert_statement_roundtrip::<Constant<ArithValue, ArithType>>(source, &[]);
    }
}

#[test]
fn test_standalone_constant_numeric_width_roundtrip() {
    for source in [
        "%x = constant 1 -> i32",
        "%x = constant 200 -> u8",
        "%x = constant 1.5 -> f32",
    ] {
        roundtrip::assert_statement_roundtrip::<Constant<ArithValue, ArithType>>(source, &[]);
    }
}

#[test]
fn test_standalone_constant_non_finite_roundtrip() {
    for width in ["f32", "f64"] {
        for literal in ["inf", "-inf", "NaN", "nan"] {
            let source = format!("%x = constant {literal} -> {width}");
            roundtrip::assert_statement_roundtrip::<Constant<ArithValue, ArithType>>(&source, &[]);
        }
    }
}

#[test]
fn test_arith_value_rejects_out_of_range_integer_literal() {
    assert!(parse_ast::<ArithValue>("9223372036854775808").is_err());
}

#[test]
fn test_standalone_constant_keeps_broader_annotation() {
    // `i64` keeps the default `Typeof::resolve_annotation`, which trusts the
    // annotation: a constant may be stored under its lattice's top type.
    roundtrip::assert_statement_roundtrip::<Constant<i64, kirin_test_languages::SimpleType>>(
        "%x = constant 1 -> any",
        &[],
    );
}

#[test]
fn test_standalone_constant_rejects_out_of_range_width() {
    let mut stage = StageInfo::<Constant<ArithValue, ArithType>>::default();
    let error =
        ParseStatementTextExt::parse_statement(&mut stage, "%x = constant 300 -> i8").unwrap_err();
    assert!(
        matches!(error, ChumskyError::Emit(EmitError::Custom(message))
        if message.contains("constant %x has type i64, incompatible with annotation i8"))
    );
}

#[test]
fn test_standalone_constant_rejects_incompatible_type() {
    let mut stage = StageInfo::<Constant<ArithValue, ArithType>>::default();
    let error =
        ParseStatementTextExt::parse_statement(&mut stage, "%x = constant 42 -> f64").unwrap_err();
    assert!(
        matches!(error, ChumskyError::Emit(EmitError::Custom(message))
        if message.contains("constant %x has type i64, incompatible with annotation f64"))
    );
}

#[test]
fn test_namespaced_constant_statement_roundtrip() {
    roundtrip::assert_statement_roundtrip::<NamespacedConstantLanguage>(
        "%x = arith.constant 42",
        &[],
    );
}
