//! Fast keyword selection must preserve ordered alternatives and diagnostics.
#![cfg(all(feature = "parser", feature = "simple-language"))]

use kirin_chumsky::{HasParser, parse_ast};
use kirin_ir::{Dialect, Placeholder, ResultValue, SSAValue};
use kirin_test_languages::SimpleType;

#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Arithmetic {
    #[chumsky(format = "$shift {count} times {value}")]
    Shift { count: u32, value: SSAValue },
    #[chumsky(format = "$bits.xor({args})")]
    Xor {
        args: Vec<SSAValue>,
        results: Vec<ResultValue>,
    },
    #[chumsky(format = "$bits.split({input})")]
    Split {
        input: SSAValue,
        left: ResultValue,
        right: ResultValue,
    },
    #[chumsky(format = "$bits {count}")]
    Count { count: u32 },
    #[chumsky(format = "$bits.xor({input})")]
    Alternate { input: SSAValue },
    #[chumsky(format = "$neg {input}")]
    Neg { input: SSAValue, out: ResultValue },
    #[chumsky(format = "$neg {input}")]
    Neg2 {
        input: SSAValue,
        low: ResultValue,
        high: ResultValue,
    },
    #[chumsky(format = "$neg {input} ! {count}")]
    Neg3 { input: SSAValue, count: u32 },
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Wrapped {
    #[chumsky(format = "arith.shift {count} by {other} now")]
    Earlier { count: u32, other: u32 },
    #[chumsky(format = "$push {value}")]
    Push { value: u32 },
    #[chumsky(format = "$pop {count}")]
    Pop { count: u32 },
    #[chumsky(format = "$stop {count}")]
    Stop { count: u32 },
    #[chumsky(format = "$reset {count}")]
    Reset { count: u32 },
    #[wraps]
    #[chumsky(format = "arith")]
    Ops(Arithmetic),
    #[chumsky(format = "$push2 {value}")]
    Push2 { value: u32 },
    #[chumsky(format = "$a1 {value}")]
    A1 { value: u32 },
    #[chumsky(format = "$a2 {value}")]
    A2 { value: u32 },
    #[chumsky(format = "$a3 {value}")]
    A3 { value: u32 },
    #[wraps]
    #[chumsky(format = "inner")]
    Inner(Arithmetic),
}

#[test]
fn namespaced_keyword_after_result_list() {
    let text = "%a, %b = arith.bits.split(%v)";
    let ast = parse_ast::<Wrapped>(text).unwrap();
    let WrappedAST::Ops(ArithmeticAST::Split { left, right, .. }) = ast.root() else {
        panic!("expected a split")
    };
    assert_eq!(left.name.value, "a");
    assert_eq!(right.name.value, "b");
    assert_eq!(right.name.span.into_range(), 4..6);
    assert!(parse_ast::<Wrapped>("%v = arith.bits.split(%v)").is_err());
    assert!(parse_ast::<Wrapped>("%a, %b = other.bits.split(%v)").is_err());
}

#[test]
fn preserves_priority_even_without_a_result_prefix() {
    assert!(matches!(
        parse_ast::<Arithmetic>("bits.xor(%a)").unwrap().root(),
        ArithmeticAST::Xor { .. }
    ));
    assert!(matches!(
        parse_ast::<Arithmetic>("bits 3").unwrap().root(),
        ArithmeticAST::Count { count: 3 }
    ));
}

#[test]
fn preserves_earlier_alternatives_furthest_error() {
    let errors = parse_ast::<Wrapped>("arith.shift 1 by 2 later").unwrap_err();
    assert_eq!(errors[0].span.into_range(), 19..24);
}

#[test]
fn failed_lookahead_keeps_keyword_diagnostics() {
    let errors = parse_ast::<Arithmetic>("%a, %b = bits.unknown").unwrap_err();
    assert_eq!(errors[0].span.into_range(), 14..21);
    assert!(errors[0].message.contains("xor"));
    assert!(errors[0].message.contains("split"));
    let errors = parse_ast::<Wrapped>("push wrong").unwrap_err();
    assert_eq!(errors[0].span.into_range(), 5..10);
}

fn first_error<L: for<'t> HasParser<'t>>(text: &str) -> (std::ops::Range<usize>, String) {
    let errors = parse_ast::<L>(text).unwrap_err();
    (errors[0].span.into_range(), errors[0].message.clone())
}

#[test]
fn overloads_select_by_result_count() {
    assert!(matches!(
        parse_ast::<Arithmetic>("%x = neg %a").unwrap().root(),
        ArithmeticAST::Neg { .. }
    ));
    assert!(matches!(
        parse_ast::<Arithmetic>("%x, %y = neg %a").unwrap().root(),
        ArithmeticAST::Neg2 { .. }
    ));
    assert!(matches!(
        parse_ast::<Arithmetic>("neg %a ! 3").unwrap().root(),
        ArithmeticAST::Neg3 { count: 3, .. }
    ));
}

// The errors below are those of trying every alternative in declaration
// order. Chumsky keeps the span and found token of the first error at the
// furthest position, so the dispatch must not record a failure early.
#[test]
fn result_count_mismatch_reports_like_ordered_choice() {
    assert_eq!(
        first_error::<Arithmetic>("%x, %y, %z = neg %a"),
        (
            13..16,
            "found 'neg' expected identifier 'bits', or something else".to_string()
        )
    );
    assert_eq!(
        first_error::<Arithmetic>("bits x"),
        (5..6, "found 'x' expected '.', or u32".to_string())
    );
}

#[test]
fn unknown_keyword_lists_expectations_in_declaration_order() {
    let expected = "expected 'arith', identifier 'push', identifier 'pop', \
        identifier 'stop', identifier 'reset', identifier 'arith', result name list, \
        identifier 'push2', identifier 'a1', identifier 'a2', identifier 'a3', \
        or identifier 'inner'";
    assert_eq!(
        first_error::<Wrapped>("zzz 1"),
        (0..3, format!("found 'zzz' {expected}"))
    );
    assert_eq!(
        first_error::<Wrapped>(""),
        (0..0, format!("found end of input {expected}"))
    );
}
