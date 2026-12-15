//! Fast keyword selection must preserve ordered alternatives and diagnostics.
#![cfg(all(feature = "parser", feature = "simple-language"))]

use std::cell::Cell;

use kirin_chumsky::chumsky::prelude::{Parser, custom};
use kirin_chumsky::{BoxedParser, DirectlyParsable, HasParser, ParseField, TokenInput, parse_ast};
use kirin_ir::{Dialect, Placeholder, ResultValue, SSAValue, Symbol};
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
    Push {
        #[chumsky(with = Tracked)]
        value: u32,
    },
    #[chumsky(format = "$pop {count}")]
    Pop { count: u32 },
    #[chumsky(format = "$stop {count}")]
    Stop { count: u32 },
    #[chumsky(format = "$reset {count}")]
    Reset {
        #[chumsky(with = Tracked)]
        count: u32,
    },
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

// A typed variadic result list fails through `try_map`, which drops the
// errors recorded before it. Ordered choice runs `Call` before the others.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Typed {
    #[chumsky(format = "$call {target}({args}) -> {results:type}")]
    Call {
        target: Symbol,
        args: Vec<SSAValue>,
        results: Vec<ResultValue>,
    },
    #[chumsky(format = "$a {x}")]
    A { x: u32 },
    #[chumsky(format = "$b {x}")]
    B { x: u32 },
    #[chumsky(format = "$c {x}")]
    C { x: u32 },
    #[chumsky(format = "$neg {x} -> {r:type}")]
    Neg { x: SSAValue, r: ResultValue },
}

#[test]
fn earlier_typed_result_list_keeps_selected_diagnostics() {
    let cases = [
        (
            "%r = neg %x ->",
            14..14,
            "found end of input expected type annotation",
        ),
        ("%r = neg 1 -> i64", 9..10, "found '1' expected SSA value"),
        (
            "%r = neg %x i64",
            12..15,
            "found 'i64' expected ':', or '->'",
        ),
        ("a x", 2..3, "found 'x' expected u32"),
    ];
    for (text, span, message) in cases {
        assert_eq!(
            first_error::<Typed>(text),
            (span, message.to_string()),
            "{text}"
        );
    }
}

// A field-led statement after a keyword run: when no keyword matches, the
// run's failures still count, as in ordered choice.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Pairs {
    #[chumsky(format = "$k1 {v}")]
    K1 {
        v: SSAValue,
        l: ResultValue,
        r: ResultValue,
    },
    #[chumsky(format = "$k2 {v}")]
    K2 {
        v: SSAValue,
        l: ResultValue,
        r: ResultValue,
    },
    #[chumsky(format = "$k3 {v}")]
    K3 {
        v: SSAValue,
        l: ResultValue,
        r: ResultValue,
    },
    #[chumsky(format = "$k4 {v}")]
    K4 {
        v: SSAValue,
        l: ResultValue,
        r: ResultValue,
    },
    #[chumsky(format = "{v}")]
    Bare { v: SSAValue },
}

#[test]
fn unmatched_head_keeps_the_runs_diagnostics() {
    let keywords = "identifier 'k1', identifier 'k2', identifier 'k3', or identifier 'k4'";
    let cases = [
        (
            "%a, %b = zzz %c",
            9..12,
            format!("found 'zzz' expected {keywords}"),
        ),
        (
            "%a, = k1 %c",
            4..5,
            "found '=' expected SSA value".to_string(),
        ),
        (
            "%a %b",
            3..5,
            "found '%b' expected ',', '=', ':', or end of input".to_string(),
        ),
        (
            "%a, %b = ",
            9..9,
            format!("found end of input expected {keywords}"),
        ),
    ];
    for (text, span, message) in cases {
        assert_eq!(first_error::<Pairs>(text), (span, message), "{text}");
    }
    assert!(matches!(
        parse_ast::<Pairs>("%a").unwrap().root(),
        PairsAST::Bare { .. }
    ));
}

thread_local! {
    static LEAF_PARSES: Cell<usize> = const { Cell::new(0) };
}

/// A `u32` that counts how often its parser runs.
#[derive(Debug, Clone, PartialEq)]
struct Counted(u32);

impl<'t> HasParser<'t> for Counted {
    type Output = Counted;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Counted> {
        let value = u32::parser::<I>();
        custom(move |input| {
            LEAF_PARSES.with(|n| n.set(n.get() + 1));
            input.parse(&value).map(Counted)
        })
        .boxed()
    }
}

impl DirectlyParsable for Counted {}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Leaf {
    #[chumsky(format = "$leaf {x}")]
    Leaf { x: Counted },
}

// Four keyword variants form a run, so each level dispatches before
// falling through to the wrapped language.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Level<L: Dialect<Type = SimpleType>> {
    #[chumsky(format = "$p1 {x}")]
    P1 { x: u32 },
    #[chumsky(format = "$p2 {x}")]
    P2 { x: u32 },
    #[chumsky(format = "$p3 {x}")]
    P3 { x: u32 },
    #[chumsky(format = "$p4 {x}")]
    P4 { x: u32 },
    #[wraps]
    Inner(L),
}

type Deep = Level<Level<Level<Level<Level<Level<Level<Level<Level<Level<Leaf>>>>>>>>>>;

#[test]
fn wrapped_tails_parse_once_per_level() {
    // A failed parse is repeated once without folding bodies, so an error
    // costs two parses, however deep the wrappers nest.
    for (text, parses) in [("leaf 1", 1), ("leaf x", 2)] {
        LEAF_PARSES.with(|n| n.set(0));
        let _ = parse_ast::<Deep>(text);
        assert_eq!(LEAF_PARSES.with(Cell::get), parses, "{text}");
    }
}

// `Ret` is shadowed by `Void`: it may stop right after its keyword, where
// `Void` still fails. Ordered choice runs `Void` first and keeps its error.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Ret {
    #[chumsky(format = "$ret.void[ {marker}]")]
    Void { marker: Option<u32> },
    #[chumsky(format = "$ret[ {values}]")]
    Ret { values: Vec<SSAValue> },
    #[chumsky(format = "$br {x}")]
    Br { x: u32 },
    #[chumsky(format = "$jmp {x}")]
    Jmp { x: u32 },
}

#[test]
fn shadowed_selection_keeps_the_earlier_variants_errors() {
    let cases = [
        ("ret.vod", 4..7, "found 'vod' expected 'void'"),
        ("ret.", 4..4, "found end of input expected 'void'"),
        (
            "ret 1",
            4..5,
            "found '1' expected '.', SSA value, or end of input",
        ),
    ];
    for (text, span, message) in cases {
        assert_eq!(
            first_error::<Ret>(text),
            (span, message.to_string()),
            "{text}"
        );
    }
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Far {
    #[chumsky(format = "$a {x} {y} {z}")]
    Far { x: u32, y: u32, z: u32 },
}

// `Typed::Call` drops the errors recorded before it when it fails, here
// those of `Far`, which reach further than `Typed::A` stops.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Outer {
    #[wraps]
    First(Far),
    #[wraps]
    Second(Typed),
}

#[test]
fn selection_after_typed_results_erases_like_ordered_choice() {
    let cases = [
        ("a 1 2", 4..5, "found '2' expected end of input"),
        ("a 1 x", 4..5, "found 'x' expected end of input"),
    ];
    for (text, span, message) in cases {
        assert_eq!(
            first_error::<Outer>(text),
            (span, message.to_string()),
            "{text}"
        );
    }
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Checked {
    #[chumsky(format = "$call {target}({args}) -> {results:type}")]
    Call {
        target: Symbol,
        args: Vec<SSAValue>,
        results: Vec<ResultValue>,
    },
    #[chumsky(format = "$p {x}")]
    P { x: Counted },
    #[chumsky(format = "$q.r {x}")]
    R { x: u32 },
    #[chumsky(format = "$q {x}")]
    Q { x: Counted },
}

// A selected variant that must keep earlier variants' diagnostics still
// parses once.
#[test]
fn checked_selection_parses_once() {
    for text in ["p 1", "q 1"] {
        LEAF_PARSES.with(|n| n.set(0));
        assert!(parse_ast::<Checked>(text).is_ok(), "{text}");
        assert_eq!(LEAF_PARSES.with(Cell::get), 1, "{text}");
    }
}

thread_local! {
    static BUILDS: Cell<usize> = const { Cell::new(0) };
}

struct Tracked;
impl<'t> ParseField<'t, u32> for Tracked {
    type Parsed = u32;
    fn parse_field<I: TokenInput<'t>>() -> BoxedParser<'t, I, u32> {
        BUILDS.set(BUILDS.get() + 1);
        u32::parser()
    }
}

#[test]
fn builds_only_the_attempted_parsers_and_reuses_them() {
    use kirin_chumsky::Token;

    BUILDS.set(0);
    let parser = Wrapped::parser::<&[Token]>();
    parser
        .parse(&[Token::Identifier("pop"), Token::Int("1")])
        .unwrap();
    assert_eq!(BUILDS.get(), 0);
    for _ in 0..2 {
        parser
            .parse(&[Token::Identifier("push"), Token::Int("2")])
            .unwrap();
    }
    assert_eq!(BUILDS.get(), 1);
    assert!(parser.parse(&[Token::Identifier("unknown")]).has_errors());
    assert_eq!(BUILDS.get(), 2);
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky, format = "$run {count}")]
struct Command {
    #[chumsky(with = Tracked)]
    count: u32,
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Host {
    #[wraps]
    Ops(Arithmetic),
    #[wraps]
    #[chumsky(format = "other")]
    Other(Command),
    #[chumsky(format = "$tail {value}")]
    Tail {
        #[chumsky(with = Tracked)]
        value: u32,
    },
}

#[test]
fn leading_wrapper_routes_like_any_other_alternative() {
    use Token::{Dot, Identifier, Int};
    use kirin_chumsky::{Token, chumsky::Parser};

    BUILDS.set(0);
    let parser = Host::parser::<&[Token]>();
    parser.parse(&[Identifier("bits"), Int("2")]).unwrap();
    assert_eq!(BUILDS.get(), 0);
    for _ in 0..2 {
        parser
            .parse(&[Identifier("other"), Dot, Identifier("run"), Int("3")])
            .unwrap();
    }
    assert_eq!(BUILDS.get(), 1);
    parser.parse(&[Identifier("tail"), Int("4")]).unwrap();
    assert_eq!(BUILDS.get(), 2);
    let error = parse_ast::<Host>("shift 1 later").unwrap_err();
    assert_eq!(error[0].span.into_range(), 8..13);
}

// Graph-like hosts mix direct body owners with trailing wrapped dialects.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Routed {
    #[chumsky(format = "fn {count}")]
    Definition {
        #[chumsky(with = Tracked)]
        count: u32,
    },
    #[chumsky(format = "$scope {body}")]
    Scope { body: kirin_ir::DiGraph },
    #[chumsky(format = "$run {count} now")]
    Immediate { count: u32 },
    #[wraps]
    Direct(Command),
    #[wraps]
    #[chumsky(format = "other")]
    Other(Command),
}

#[test]
fn direct_regions_and_wrappers_skip_unrelated_parsers() {
    BUILDS.set(0);
    let input = "scope digraph ^outer() { scope digraph ^inner() { other.run 7; yield; }; yield; }";
    let parsed = parse_ast::<Routed>(input).unwrap();
    assert!(matches!(parsed.root(), RoutedAST::Scope { .. }));
    // Only the namespaced command constructs a Tracked parser. The two
    // scopes must not fall back to trying the literal-led definition.
    assert_eq!(BUILDS.get(), 1);
}

#[test]
fn shared_head_keeps_priority_and_falls_back_after_a_failed_suffix() {
    assert!(matches!(
        parse_ast::<Routed>("run 7 now").unwrap().root(),
        RoutedAST::Immediate { count: 7 }
    ));
    assert!(matches!(
        parse_ast::<Routed>("run 7").unwrap().root(),
        RoutedAST::Direct(_)
    ));
    assert_eq!(first_error::<Routed>("run wrong").0, 4..9);
}

// A wrapped dialect that wraps others and has a variadic result list still
// reports what it admits. A field-led alternative reports nothing, so it
// runs in declaration order, but routing continues past it.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Composite {
    #[wraps]
    Ops(Arithmetic),
    #[wraps]
    #[chumsky(format = "other")]
    Other(Command),
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Layered {
    #[chumsky(format = "{count} times")]
    Bare {
        #[chumsky(with = Tracked)]
        count: u32,
    },
    #[wraps]
    Nested(Composite),
    #[wraps]
    #[chumsky(format = "late")]
    Late(Command),
}

#[test]
fn unknown_and_composite_alternatives_keep_routing() {
    BUILDS.set(0);
    let parsed = parse_ast::<Layered>("late.run 3").unwrap();
    assert!(matches!(parsed.root(), LayeredAST::Late(_)));
    // `Bare` runs first in declaration order; `Nested` rejects the head,
    // so its `other.run` parser is never built.
    assert_eq!(BUILDS.get(), 2);
    assert!(matches!(
        parse_ast::<Layered>("%a, %b = bits.xor(%v)")
            .unwrap()
            .root(),
        LayeredAST::Nested(CompositeAST::Ops(ArithmeticAST::Xor { .. }))
    ));
    assert!(matches!(
        parse_ast::<Layered>("4 times").unwrap().root(),
        LayeredAST::Bare { count: 4 }
    ));
    assert_eq!(first_error::<Layered>("late.run x").0, 9..10);
}

// Under a namespace, the host still routes, and literal-led alternatives
// are matched without the namespace.
#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
enum Spaced {
    #[wraps]
    #[chumsky(format = "ns")]
    Inner(Routed),
}

#[test]
fn namespaced_hosts_route_their_alternatives() {
    BUILDS.set(0);
    let parsed = parse_ast::<Spaced>("ns.other.run 7").unwrap();
    assert!(matches!(
        parsed.root(),
        SpacedAST::Inner(RoutedAST::Other(_))
    ));
    assert_eq!(BUILDS.get(), 1);
    BUILDS.set(0);
    let parsed = parse_ast::<Spaced>("fn 3").unwrap();
    assert!(matches!(
        parsed.root(),
        SpacedAST::Inner(RoutedAST::Definition { count: 3 })
    ));
    assert_eq!(BUILDS.get(), 1);
    assert!(matches!(
        parse_ast::<Spaced>("ns.run 7 now").unwrap().root(),
        SpacedAST::Inner(RoutedAST::Immediate { count: 7 })
    ));
}
