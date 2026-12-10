//! Round trips of derived type enums whose variants have fields or
//! multi-token formats, using the types in `kirin-test-types`.

use kirin::parsers::{HasParser, parse_ast};
use kirin_test_types::{Label, Marker, Scalar, Shape, Size, Wrapper};

fn assert_roundtrip<T>(value: T, text: &str)
where
    T: for<'t> HasParser<'t, Output = T> + std::fmt::Display + std::fmt::Debug + PartialEq,
{
    assert_eq!(value.to_string(), text);
    let parsed = parse_ast::<T>(text).unwrap_or_else(|errors| panic!("{text}: {errors:?}"));
    assert_eq!(parsed, value);
    assert_eq!(parsed.to_string(), text);
}

#[test]
fn every_variant_prints_the_text_it_parses() {
    let cases = [
        (Shape::Unit, "unit"),
        (Shape::Point, "point"),
        (Shape::BoxedNone, "Boxed[none]"),
        (Shape::Boxed(Size::Small), "Boxed[small]"),
        (Shape::Boxed(Size::Large), "Boxed[large]"),
        (Shape::Pair(Size::Small, Size::Large), "Pair[small, large]"),
        (
            Shape::Map {
                from: Size::Large,
                to: Size::Small,
            },
            "Map{large -> small}",
        ),
    ];
    for (value, text) in cases {
        assert_roundtrip(value, text);
    }
}

#[test]
fn parsing_ignores_whitespace_between_tokens() {
    assert_eq!(
        parse_ast::<Shape>(" Pair [ small ,large ] ").unwrap(),
        Shape::Pair(Size::Small, Size::Large)
    );
    assert_eq!(
        parse_ast::<Shape>("Boxed [none]").unwrap(),
        Shape::BoxedNone
    );
}

#[test]
fn nested_type_enums_round_trip_through_doubled_brackets() {
    assert_roundtrip(
        Wrapper::Wrap(Shape::Boxed(Size::Small)),
        "Wrap[Boxed[small]]",
    );
    assert_roundtrip(Wrapper::Wrap(Shape::Unit), "Wrap[unit]");
}

#[test]
fn malformed_input_is_rejected() {
    for text in [
        "Boxed",
        "Boxed[small",
        "Boxed small]",
        "Boxed small",
        "Boxed[medium]",
        "Boxed[]",
        "Pair[small]",
        "Pair[small large]",
        "Map{small small}",
        "unit unit",
    ] {
        assert!(parse_ast::<Shape>(text).is_err(), "accepted {text:?}");
    }
    for text in ["Wrap[small]", "Wrap[Boxed[small]", "Wrap Boxed[small]"] {
        assert!(parse_ast::<Wrapper>(text).is_err(), "accepted {text:?}");
    }
}

#[test]
fn newtype_variants_without_a_format_print_and_parse_their_field() {
    assert_roundtrip(Scalar::Int(2), "2");
    assert_roundtrip(Scalar::Int(-7), "-7");
    assert_roundtrip(Scalar::Flag(true), "true");
    assert_roundtrip(Scalar::Flag(false), "false");
    assert!(parse_ast::<Scalar>("small").is_err());
}

#[test]
fn a_field_variant_is_tried_before_a_unit_variant_of_equal_length() {
    assert_roundtrip(Marker::Bare, "tag");
    assert_roundtrip(Marker::Labelled(Label::Sized(Size::Small)), "tag[small]");
    assert!(parse_ast::<Marker>("tag[]").is_err());
}

#[test]
fn an_enum_starting_with_a_field_reports_what_its_fields_expect() {
    let errors = parse_ast::<Scalar>("small").unwrap_err();
    let message = format!("{errors:?}");
    assert!(message.contains("expected i64, or bool"), "{message}");

    let errors = parse_ast::<Shape>("medium").unwrap_err();
    let message = format!("{errors:?}");
    assert!(message.contains("shape"), "{message}");
}

#[test]
fn derived_pretty_print_uses_display() {
    fn assert_via_display<T: kirin::pretty::PrettyPrintViaDisplay>() {}
    assert_via_display::<Shape>();
    assert_via_display::<Wrapper>();
    assert_via_display::<Scalar>();
    assert_via_display::<Marker>();
}
