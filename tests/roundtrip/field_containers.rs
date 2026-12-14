use kirin::prelude::*;
use kirin_test_languages::{FieldContainerLanguage as Language, SizedSamples};
use kirin_test_utils::roundtrip;

#[test]
fn default_lists_and_optional_clauses() {
    for (input, expected) in [
        ("literal []", "literal []"),
        ("literal [1.0, 2.0,]", "literal [1.0, 2.0]"),
        ("retry 3", "retry 3"),
        ("retry 3, limit 10", "retry 3, limit 10"),
        ("retry_window 3", "retry_window 3"),
        (
            "retry_window 3, limit 10, timeout 30",
            "retry_window 3, limit 10, timeout 30",
        ),
        ("samples [1, 2,]", "samples [1, 2]"),
        ("bindings @f<1, 2>[3, 4]", "bindings @f<1, 2>[3, 4]"),
        ("bindings @f<>[]", "bindings @f<>[]"),
        ("mixed", "mixed"),
        ("mixed [], limit 7", "mixed [], limit 7"),
        ("mixed [1, 2], limit 7", "mixed [1, 2], limit 7"),
    ] {
        assert_rendered(input, expected);
    }
    assert!(parse("retry 3, limit").is_err());
    assert!(parse("retry_window 3, limit 10").is_err());
    assert_error("samples [1]", "expected 2 items, found 1");
    assert_error("samples [1, 2, 3]", "expected 2 items, found 3");
}

#[test]
fn aliased_containers_emit_distinct_item_asts_and_round_trip_adjacent_brackets() {
    for (input, expected) in [
        ("nested [[1]], [[2], [3]]", "nested [[1]], [[2], [3]]"),
        ("nested [ [1] ], [ [2], [3] ]", "nested [[1]], [[2], [3]]"),
        (
            "nested [ [1] ], [ [2], [3] ], [4]",
            "nested [[1]], [[2], [3]], [4]",
        ),
    ] {
        assert_rendered(input, expected);
    }
}

#[test]
fn default_maps_emit_in_key_order() {
    for (input, expected) in [
        (r#"sorted ["z": 1, "a": 2]"#, r#"sorted ["a": 2, "z": 1]"#),
        (r#"config ["z": 1, "a": 2]"#, r#"config ["a": 2, "z": 1]"#),
        (r#"config ["a": 2, "z": 1,]"#, r#"config ["a": 2, "z": 1]"#),
        ("sorted []", "sorted []"),
        ("config []", "config []"),
    ] {
        assert_rendered(input, expected);
    }
    assert_error(r#"sorted ["a": 1, "a": 2]"#, "duplicate map key");
    assert_error(r#"config ["a": 1, "a": 2]"#, "duplicate map key");
}

#[test]
fn foreign_list_adapter_emits_into_aliased_smallvec() {
    for (input, expected, spills) in [
        ("inline 9", "inline 9", false),
        ("inline 9 []", "inline 9", false),
        ("inline 9 [1, 2]", "inline 9 [1, 2]", false),
        ("inline 9 [1, 2, 3]", "inline 9 [1, 2, 3]", true),
    ] {
        assert_rendered(input, expected);
        let (stage, statement) = roundtrip::emit_statement::<Language>(input, &[]);
        let Language::Inline { values, .. } = statement.expect_info(&stage).definition() else {
            panic!("expected inline statement");
        };
        assert_eq!(values.spilled(), spills);
    }
}

#[test]
fn foreign_map_adapter_keeps_input_order() {
    let input = r#"ordered ["z": 1, "a": 2]"#;
    assert_rendered(input, input);
    let (stage, statement) = roundtrip::emit_statement::<Language>(input, &[]);
    let Language::Ordered { entries } = statement.expect_info(&stage).definition() else {
        panic!("expected ordered statement");
    };
    assert_eq!(entries.keys().collect::<Vec<_>>(), ["z", "a"]);
    assert_error(r#"ordered ["a": 1, "a": 2]"#, "duplicate map key");
}

#[test]
fn foreign_vec_name_uses_the_bounded_adapter() {
    for input in ["bounded []", "bounded [1]", "bounded [1, 2]"] {
        assert_rendered(input, input);
    }
    assert_error("bounded [1, 2, 3]", "bounded list accepts at most 2 items");
}

#[test]
fn parses_a_complete_kirin_program_from_a_file() {
    let source = include_str!("fixtures/field_containers.kirin");
    let expected = include_str!("fixtures/field_containers.expected.kirin");
    let mut program = Program::<StageInfo<Language>>::new();
    assert_eq!(
        program.parse(source).expect("fixture should parse").len(),
        1
    );
    let printed = program.sprint();
    assert_eq!(printed.trim_end(), expected.trim_end());
    let mut reparsed = Program::<StageInfo<Language>>::new();
    assert_eq!(
        reparsed
            .parse(&printed)
            .expect("printed program should parse")
            .len(),
        1
    );
    assert_eq!(reparsed.sprint(), printed);
}

#[test]
fn diagnoses_a_duplicate_map_key_in_a_kirin_program() {
    let source = include_str!("fixtures/field_containers_duplicate_key.kirin");
    let error = Program::<StageInfo<Language>>::new()
        .parse(source)
        .expect_err("duplicate map key should be rejected");
    assert!(error.to_string().contains("duplicate map key"), "{error}");
}

#[test]
fn defaulted_generic_array_roundtrips() {
    let ast = parse_ast::<SizedSamples>("sized [1, 2]").expect("AST should parse");
    assert!(format!("{:?}", ast.0).contains("[1, 2]"));
    assert!(parse_ast::<SizedSamples<u32, 3>>("sized [1, 2]").is_err());
    assert!(parse_ast::<SizedSamples<u16, 0>>("sized []").is_ok());
    let (stage, statement) = roundtrip::emit_statement::<SizedSamples>("sized [1, 2]", &[]);
    assert_eq!(statement.expect_info(&stage).definition().values, [1, 2]);
    assert_eq!(
        roundtrip::render_statement(&stage, statement).trim(),
        "sized [1, 2]"
    );
}

fn assert_rendered(input: &str, expected: &str) {
    let (stage, statement) = roundtrip::emit_statement::<Language>(input, &[]);
    assert_eq!(
        roundtrip::render_statement(&stage, statement).trim(),
        expected
    );
    let (stage, statement) = roundtrip::emit_statement::<Language>(expected, &[]);
    assert_eq!(
        roundtrip::render_statement(&stage, statement).trim(),
        expected
    );
}

fn parse(input: &str) -> Result<Statement, kirin::parsers::ChumskyError> {
    ParseStatementTextExt::parse_statement(&mut StageInfo::<Language>::default(), input)
}

fn assert_error(input: &str, expected: &str) {
    let error = parse(input).expect_err("expected parse to fail");
    assert!(error.to_string().contains(expected), "{input}: {error:?}");
}

#[test]
fn string_attributes_decode_then_validate_and_print_escaped_text() {
    assert_rendered(
        r#"labels [bare, "space \u{22}quote\u{22}\\path\n"]"#,
        r#"labels ["bare", "space \"quote\"\\path\n"]"#,
    );
    assert_error(r#"labels ["valid", ""]"#, "empty label");
}
