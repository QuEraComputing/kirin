//! Round trips of derived type enums whose variants have fields or
//! multi-token formats.

use kirin::parsers::{HasParser, PrettyPrint, parse_ast};

#[derive(Clone, Copy, Debug, PartialEq, Eq, HasParser, PrettyPrint)]
enum Inner {
    #[chumsky(format = "small")]
    Small,
    #[chumsky(format = "large")]
    Large,
}

#[derive(Clone, Debug, PartialEq, Eq, HasParser, PrettyPrint)]
enum Shape {
    #[chumsky(format = "unit")]
    Unit,
    #[chumsky(format = "point")]
    Point,
    #[chumsky(format = "Boxed[[none]]")]
    BoxedNone,
    #[chumsky(format = "Boxed[[{0}]]")]
    Boxed(Inner),
    #[chumsky(format = "Pair[[{0}, {1}]]")]
    Pair(Inner, Inner),
    #[chumsky(format = "Map{{ {from} -> {to} }}")]
    Map { from: Inner, to: Inner },
}

#[derive(Clone, Debug, PartialEq, Eq, HasParser, PrettyPrint)]
enum Outer {
    #[chumsky(format = "Wrap[[{0}]]")]
    Wrap(Shape),
}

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
        (Shape::Boxed(Inner::Small), "Boxed[small]"),
        (Shape::Boxed(Inner::Large), "Boxed[large]"),
        (
            Shape::Pair(Inner::Small, Inner::Large),
            "Pair[small, large]",
        ),
        (
            Shape::Map {
                from: Inner::Large,
                to: Inner::Small,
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
        Shape::Pair(Inner::Small, Inner::Large)
    );
    assert_eq!(
        parse_ast::<Shape>("Boxed [none]").unwrap(),
        Shape::BoxedNone
    );
}

#[test]
fn nested_type_enums_round_trip_through_doubled_brackets() {
    assert_roundtrip(
        Outer::Wrap(Shape::Boxed(Inner::Small)),
        "Wrap[Boxed[small]]",
    );
    assert_roundtrip(Outer::Wrap(Shape::Unit), "Wrap[unit]");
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
        assert!(parse_ast::<Outer>(text).is_err(), "accepted {text:?}");
    }
}

#[test]
fn derived_pretty_print_uses_display() {
    fn assert_via_display<T: kirin::pretty::PrettyPrintViaDisplay>() {}
    assert_via_display::<Shape>();
    assert_via_display::<Outer>();
}
