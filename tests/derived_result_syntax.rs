use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_test_utils::roundtrip;

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Example {
    #[chumsky(format = "$call {callee}({arg}), pi/{denominator}")]
    Call {
        callee: SSAValue,
        arg: SSAValue,
        denominator: u32,
        first: ResultValue,
        second: ResultValue,
    },
    #[chumsky(format = "$project {obj}.x[[{index}]]")]
    Project {
        obj: SSAValue,
        index: u32,
        result: ResultValue,
    },
    #[chumsky(format = "$map {tag} ({args}), pi/{denominator}")]
    Map {
        tag: SSAValue,
        args: Vec<SSAValue>,
        denominator: u32,
        results: Vec<ResultValue>,
    },
}

#[test]
fn preserves_punctuation_and_result_names() {
    for source in [
        "%a, %b = call %f(%v), pi/4",
        "%a = project %v.x[0]",
        "%a, %b = map %f (%v, %w), pi/2",
    ] {
        let (stage, statement) = roundtrip::emit_statement::<Example>(
            source,
            &[
                ("f", ArithType::F64),
                ("v", ArithType::F64),
                ("w", ArithType::F64),
            ],
        );
        assert_eq!(roundtrip::render_statement(&stage, statement), source);
    }
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum RankedLiteral {
    #[chumsky(format = "$cast {arg} as array<2x?xi64>")]
    Cast { arg: SSAValue, result: ResultValue },
}

#[test]
fn ranked_dimensions_in_format_literals_match_source() {
    let source = "%a = cast %v as array<2x?xi64>";
    let (stage, statement) =
        roundtrip::emit_statement::<RankedLiteral>(source, &[("v", ArithType::F64)]);
    assert_eq!(roundtrip::render_statement(&stage, statement), source);
}

#[test]
fn rejects_wrong_fixed_result_counts() {
    for source in [
        "%a = call %f(%v), pi/4",
        "%a, %b, %c = call %f(%v), pi/4",
        "%a, %b = project %v.x[0]",
    ] {
        assert!(
            kirin::parsers::parse_ast::<Example>(source).is_err(),
            "{source}"
        );
    }
}

#[test]
fn leaf_enum_is_the_parser_output() {
    let ast: ExampleAST<'_> = kirin::parsers::parse_ast::<Example>("%a = project %v.x[0]")
        .unwrap()
        .into_root();
    match ast {
        ExampleAST::Project { index, .. } => assert_eq!(index, 0),
        ExampleAST::Call { .. } | ExampleAST::Map { .. } => panic!("expected project"),
    }
}

#[derive(Clone, Debug, PartialEq, Dialect, HasParser)]
#[kirin(type = ArithType)]
enum Typed {
    #[chumsky(format = "$many[ -> {results:type}]")]
    Many { results: Vec<ResultValue> },
    #[chumsky(format = "$tail -> {tail:type}")]
    Tail {
        first: ResultValue,
        tail: Vec<ResultValue>,
    },
}

#[test]
fn typed_result_names_and_types_must_agree() {
    use kirin::parsers::parse_ast;
    for text in [
        "many",
        "%a = many -> i64",
        "%a, %b = many -> i64, i64",
        "%a, %b = tail -> i64",
    ] {
        parse_ast::<Typed>(text).unwrap_or_else(|err| panic!("{text}: {err:?}"));
    }
    for text in [
        "many -> i64",
        "%a = many",
        "%a = many -> i64, i64",
        "%a, %b = many -> i64",
        "%a = tail -> i64",
        "%a, %b, %c = tail -> i64",
    ] {
        assert!(parse_ast::<Typed>(text).is_err(), "{text}");
    }
}

// Adjacent punctuation must not print as a comment opener.
#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum Slashes {
    #[chumsky(format = "$floor {lhs} / / {rhs}")]
    Floor {
        lhs: SSAValue,
        rhs: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$scale {lhs} / * {rhs}")]
    Scale {
        lhs: SSAValue,
        rhs: SSAValue,
        result: ResultValue,
    },
}

#[test]
fn slashes_never_print_as_comments() {
    for source in ["%r = floor %a / / %b", "%r = scale %a / * %b"] {
        let operands = [("a", ArithType::F64), ("b", ArithType::F64)];
        let (stage, statement) = roundtrip::emit_statement::<Slashes>(source, &operands);
        let printed = roundtrip::render_statement(&stage, statement);
        let (stage, statement) = roundtrip::emit_statement::<Slashes>(&printed, &operands);
        assert_eq!(roundtrip::render_statement(&stage, statement), printed);
        assert!(
            !printed.contains("//") && !printed.contains("/*"),
            "{printed}"
        );
    }
}
