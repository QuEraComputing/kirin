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
enum DottedStatements {
    #[chumsky(format = "$link {left}.{right}")]
    Link { left: SSAValue, right: SSAValue },
    #[chumsky(format = "$slot {value}.3")]
    Slot { value: SSAValue },
    #[chumsky(format = "$index {value}.{index}")]
    Index { value: SSAValue, index: u32 },
    #[chumsky(format = "$prefix 3.{value}")]
    Prefix { value: SSAValue },
    #[chumsky(format = "$literal lead.3 {value}")]
    Literal { value: u32 },
    #[chumsky(format = "$quoted lead.{value}")]
    Quoted { value: String },
    #[chumsky(format = "$short v.1 {value}")]
    Short { value: u32 },
    #[chumsky(format = "$optional {value}[.3 {tag}]")]
    Optional {
        value: SSAValue,
        tag: Option<String>,
    },
    #[chumsky(format = "$literal_optional lead[.3 {tag}]")]
    LiteralOptional { tag: Option<String> },
    #[chumsky(format = "$strings {left}.{right}")]
    Strings { left: String, right: String },
}

#[test]
fn dots_stay_compact_when_tokens_cannot_merge() {
    let inputs = [("f", ArithType::F64), ("g", ArithType::F64)];
    let cases = [
        "link %f.%g",
        "slot %f.3",
        "index %f.3",
        "prefix 3.%f",
        "literal lead.3 7",
        r#"quoted lead."q""#,
        "short v.1 3",
        r#"optional %f.3 "q""#,
        "optional %f",
        r#"literal_optional lead.3 "q""#,
        "literal_optional lead",
        r#"strings "m"."n""#,
    ];
    let actual = cases.map(|source| {
        let (stage, statement) = roundtrip::emit_statement::<DottedStatements>(source, &inputs);
        roundtrip::render_statement(&stage, statement)
    });
    assert_eq!(actual, cases);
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

#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(type = ArithType)]
enum FormatExamples {
    #[chumsky(format = r#"$quote "tag" {value}"#)]
    Quote { value: i64 },
    #[chumsky(format = "$literal 1 . 2 {value}")]
    Literal { value: i64 },
    #[chumsky(format = "$pair {left}.{right}")]
    Pair { left: i64, right: i64 },
    #[chumsky(format = "$dots a . . b {value}")]
    Dots { value: i64 },
    #[chumsky(format = "$range a .. . b {value}")]
    Range { value: i64 },
    #[chumsky(format = "$punct <tag>? :: ! @entry #meta {value}")]
    Punctuation { value: i64 },
}

#[test]
fn statement_formats_preserve_literal_tokens() {
    use kirin::parsers::parse_ast;

    let cases = [
        (r#"quote "tag" 0"#, r#"quote "tag" 0"#),
        ("literal 1 . 2 0", "literal 1 . 2 0"),
        ("pair 1 . 2", "pair 1 . 2"),
        ("dots a . . b 0", "dots a. .b 0"),
        ("range a .. . b 0", "range a .. .b 0"),
        (
            "punct<tag> ? :: ! @entry #meta 0",
            "punct<tag> ? :: ! @entry #meta 0",
        ),
    ];
    let actual = cases.map(|(source, _)| {
        let (stage, statement) = roundtrip::emit_statement::<FormatExamples>(source, &[]);
        let printed = roundtrip::render_statement(&stage, statement);
        let parses = parse_ast::<FormatExamples>(&printed).is_ok();
        (printed, parses)
    });
    let expected = cases.map(|(_, output)| (output.to_owned(), true));
    assert_eq!(actual, expected);
}
