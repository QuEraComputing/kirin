//! Round trips of derived type enums whose variants have fields or
//! multi-token formats, using the types in `kirin-test-types`.

use kirin::parsers::{HasParser, parse_ast};
use kirin::prelude::*;
use kirin_test_types::{
    Marker, Scalar, Shape, SimpleType, Size, SlashOperator, SlashPath, Slot, Tag, TokenFormat,
    TypeName, Wrapper,
};
use kirin_test_utils::roundtrip;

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
            "Map[large -> small]",
        ),
    ];
    for (value, text) in cases {
        assert_roundtrip(value, text);
    }
}

#[test]
fn quoted_literals_keep_their_source_spelling() {
    assert_roundtrip(TokenFormat::QuotedTag, r#""ta\"g""#);
}

#[test]
fn numeric_dots_keep_their_token_boundaries() {
    assert_roundtrip(TokenFormat::DottedLiteral, "1 . 2");
    assert_roundtrip(TokenFormat::DottedPair(-12, 34), "-12 . 34");
    assert_roundtrip(TokenFormat::DottedLeft(5), "left 3 . 5");
    assert_roundtrip(TokenFormat::DottedRight(6), "right 6 . 4");
}

#[test]
fn adjacent_dot_literals_keep_their_token_boundaries() {
    assert_roundtrip(TokenFormat::SeparateDots, "a. .b");
    assert_roundtrip(TokenFormat::RangeAndDot, "a .. .b");
    assert_roundtrip(TokenFormat::DotAndEllipsis, "a. ... b");
}

#[test]
fn interpolated_operators_do_not_start_comments() {
    let path = parse_ast::<SlashPath>("path / /").unwrap().into_root();
    assert_eq!(path, SlashPath::With(SlashOperator::Divide));
    assert_roundtrip(path, "path/ /");
    assert_roundtrip(SlashPath::With(SlashOperator::Multiply), "path/ *");
    assert_roundtrip(SlashPath::TrailingSlash(SlashOperator::Divide), "trail / /");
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
        "Map[small small]",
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
fn formats_of_equal_length_are_tried_in_declaration_order() {
    assert_roundtrip(Marker::Bare, "tag");
    assert_roundtrip(Marker::Tagged(Tag::Sized(Size::Small)), "tag[small]");
    assert!(parse_ast::<Marker>("tag[]").is_err());

    assert_roundtrip(TypeName::I32, "i32");
    assert_roundtrip(TypeName::Named("f32".to_owned()), "f32");
}

#[test]
fn generic_type_enums_round_trip() {
    assert_roundtrip(Slot::<Size>::Empty, "empty");
    assert_roundtrip(Slot::Filled(Size::Large), "Slot[large]");
    assert_roundtrip(
        Slot::Filled(Shape::Boxed(Size::Small)),
        "Slot[Boxed[small]]",
    );
    assert_roundtrip(Slot::Filled(-3i64), "Slot[-3]");
    assert!(parse_ast::<Slot<Size>>("Slot[3]").is_err());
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

/// Value fields and plain formats, but `#[kirin(type = ...)]` makes it a
/// dialect rather than a type enum.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[kirin(type = SimpleType)]
enum Decls {
    #[chumsky(format = "barrier {n}")]
    Barrier { n: i64 },
}

#[test]
fn a_dialect_of_value_fields_parses_as_statements() {
    let (stage, statement) = roundtrip::emit_statement::<Decls>("barrier 3", &[]);
    let info = statement.get_info(&stage).unwrap();
    assert_eq!(info.definition(), &Decls::Barrier { n: 3 });
    assert_eq!(
        roundtrip::render_statement(&stage, statement).trim(),
        "barrier 3"
    );
}

#[test]
fn derived_pretty_print_uses_display() {
    fn assert_via_display<T: kirin::pretty::PrettyPrintViaDisplay>() {}
    assert_via_display::<Shape>();
    assert_via_display::<Wrapper>();
    assert_via_display::<Scalar>();
    assert_via_display::<Marker>();
    assert_via_display::<TypeName>();
    assert_via_display::<Slot<Size>>();
}
