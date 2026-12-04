use kirin::prelude::*;
use kirin_test_languages::FieldContainerLanguage as Language;
use kirin_test_utils::roundtrip;

#[test]
fn default_lists_and_optional_clauses() {
    for (input, expected) in [
        ("literal []", "literal []"),
        ("literal [1.0, 2.0,]", "literal [1.0, 2.0]"),
        ("retry 3", "retry 3"),
        ("retry 3, limit 10", "retry 3, limit 10"),
        ("samples [1, 2,]", "samples [1, 2]"),
        ("bindings @f<1, 2>[3, 4]", "bindings @f<1, 2>[3, 4]"),
        ("bindings @f<>[]", "bindings @f<>[]"),
    ] {
        assert_rendered(input, expected);
    }
    assert!(parse("retry 3, limit").is_err());
    assert_error("samples [1]", "expected 2 items, found 1");
    assert_error("samples [1, 2, 3]", "expected 2 items, found 3");
}

#[test]
fn default_containers_emit_distinct_item_asts_and_round_trip_adjacent_brackets() {
    for (input, expected) in [
        ("nested [ [1] ], [ [2], [3] ]", "nested [[1]],[[2], [3]]"),
        (
            "nested [ [1] ], [ [2], [3] ], [4]",
            "nested [[1]],[[2], [3]], [4]",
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
