//! A variadic result parser must preserve earlier alternatives' errors
//! whether it fails or succeeds, and a result arity mismatch must keep its
//! own message.
#![cfg(all(feature = "parser", feature = "simple-language"))]
use kirin_chumsky::prelude::*;
use kirin_ir::{Dialect, Placeholder, ResultValue, SSAValue};
use kirin_test_languages::SimpleType;

#[derive(Clone, Debug, PartialEq)]
struct Nonzero(u32);
impl<'t> HasParser<'t> for Nonzero {
    type Output = Self;
    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        u32::parser()
            .try_map(|x, span| {
                if x == 0 {
                    Err(Rich::custom(span, "invalid zero denominator"))
                } else {
                    Ok(Nonzero(x))
                }
            })
            .boxed()
    }
}
impl DirectlyParsable for Nonzero {}

#[derive(Clone, Debug, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Wrapped {
    #[chumsky(format = "$parallel ({args})[ -> {results:type}]")]
    Parallel {
        args: Vec<SSAValue>,
        results: Vec<ResultValue>,
    },
}

#[derive(Clone, Debug, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Language {
    #[chumsky(format = "$rotate {denominator}({args})[ -> {results:type}]")]
    Rotate {
        denominator: Nonzero,
        args: Vec<SSAValue>,
        results: Vec<ResultValue>,
    },
    #[chumsky(format = "$other ({args})[ -> {results:type}]")]
    Other {
        args: Vec<SSAValue>,
        results: Vec<ResultValue>,
    },
    #[chumsky(format = "$draw.private {denominator}({args})[ -> {results:type}]")]
    Draw {
        denominator: Nonzero,
        args: Vec<SSAValue>,
        results: Vec<ResultValue>,
    },
    #[chumsky(format = "$last ({args})[ -> {results:type}]")]
    Last {
        args: Vec<SSAValue>,
        results: Vec<ResultValue>,
    },
    #[wraps]
    Wrapped(Wrapped),
}

#[test]
fn attribute_error_survives_later_alternatives() {
    for input in ["%y = rotate 0(%x)", "%y = draw.private 0(%x) -> i64"] {
        let errors = parse_ast::<Language>(input).unwrap_err();
        assert!(
            errors[0].message.contains("invalid zero denominator"),
            "{errors:?}"
        );
        let offset = input.find('0').unwrap();
        assert_eq!(errors[0].span.into_range(), offset..offset + 1);
    }
}

// The arity error is recorded where the statement ends. Chumsky merges it
// with the error the type list records there and keeps that error's span.
#[test]
fn result_arity_mismatch_points_at_statement_end() {
    // `rotate` precedes later variadic alternatives; `other` sits between them.
    for input in ["%a, %b = other(%x) -> i64", "%a, %b = rotate 1(%x) -> i64"] {
        let errors = parse_ast::<Language>(input).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(
            errors[0].message,
            "result names and result types have different lengths"
        );
        assert_eq!(errors[0].span.into_range(), input.len()..input.len());
    }
}

#[test]
fn keyword_mismatch_reports_expected_keywords() {
    let input = "%y = unknown(%x)";
    let errors = parse_ast::<Language>(input).unwrap_err();
    assert!(errors[0].message.contains("found 'unknown'"), "{errors:?}");
    assert!(
        errors[0].message.contains("expected identifier 'rotate'"),
        "{errors:?}"
    );
    assert_eq!(errors[0].span.into_range(), 5..12);
}

#[derive(Clone, Debug, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Overloaded {
    #[chumsky(format = "$foo ({args})[ -> {results:type}]")]
    Typed {
        args: Vec<SSAValue>,
        results: Vec<ResultValue>,
    },
    #[chumsky(format = "$foo ({args})")]
    Pair {
        args: Vec<SSAValue>,
        a: ResultValue,
        b: ResultValue,
    },
}

#[test]
fn result_arity_mismatch_backtracks_to_shared_keyword_overload() {
    let parsed = parse_ast::<Overloaded>("%a, %b = foo(%x)").unwrap();
    let parsed = format!("{:?}", *parsed);
    assert!(parsed.starts_with("Pair"), "{parsed}");

    // No overload fits, so the variadic variant's error is reported: its
    // types were omitted and `SimpleType` does not opt in to inferring them.
    let input = "%a, %b, %c = foo(%x)";
    let errors = parse_ast::<Overloaded>(input).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(
        errors[0].message,
        "result types are required: the IR type does not set `HasParser::INFER_RESULT_TYPES`"
    );
    assert_eq!(errors[0].span.into_range(), input.len()..input.len());
}

#[derive(Clone, Debug, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Longest {
    #[chumsky(format = "$a {x} {y} {z}")]
    Three { x: u32, y: u32, z: u32 },
    #[chumsky(format = "$a {x}[ -> {results:type}]")]
    One { x: u32, results: Vec<ResultValue> },
}

#[test]
fn successful_variadic_alternative_keeps_earlier_errors() {
    // `One` parses `a 1` and the statement then fails at `2`; `Three`
    // reached further, so its error is reported.
    let errors = parse_ast::<Longest>("a 1 2 x").unwrap_err();
    assert_eq!(errors[0].message, "found 'x' expected u32");
    assert_eq!(errors[0].span.into_range(), 6..7);
}
