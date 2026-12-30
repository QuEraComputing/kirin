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
    assert_roundtrip(SlashPath::Bare, "path");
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
fn newtype_variants_print_and_parse_their_field() {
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
    assert_roundtrip(TypeName::Named("f32".to_owned()), r#""f32""#);
    assert_roundtrip(TypeName::Named("i32".to_owned()), r#""i32""#);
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

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "entry {name}[limit {limit}]")]
struct ParseOnly {
    name: String,
    limit: Option<u32>,
}

// A handwritten Display is compatible with the parser-only derive.
impl std::fmt::Display for ParseOnly {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

#[derive(Debug, Clone, PartialEq, HasParser, PrettyPrint)]
#[chumsky(value, format = "entry {name}[limit {limit}]")]
struct Printable {
    name: String,
    limit: Option<u32>,
}

#[test]
fn pretty_print_opts_in_without_changing_the_value_grammar() {
    for (source, printed, limit) in [
        ("entry main", r#"entry "main""#, None),
        ("entry main limit 4", r#"entry "main" limit 4"#, Some(4)),
    ] {
        let parsed = parse_ast::<ParseOnly>(source).unwrap();
        assert_eq!(parsed.name, "main");
        assert_eq!(parsed.limit, limit);
        assert_roundtrip(
            Printable {
                name: "main".into(),
                limit,
            },
            printed,
        );
    }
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

trait ValueType {
    type Out;
}

#[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
#[chumsky(value, format = "projected {value}")]
struct WithProjection {
    value: <Self as ValueType>::Out,
}

impl ValueType for WithProjection {
    type Out = i64;
}

#[test]
fn qualified_associated_types_can_parse_and_print() {
    assert_roundtrip(WithProjection { value: 42 }, "projected 42");
}

#[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
#[kirin(type = SimpleType)]
enum AnnotatedUnit {
    #[chumsky(format = "unit")]
    Unit,
}

#[test]
fn annotated_unit_enums_keep_the_type_enum_shorthand() {
    assert_roundtrip(AnnotatedUnit::Unit, "unit");
}

#[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
#[chumsky(value, format = "s {b}")]
struct StringValue {
    b: String,
}

#[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
#[chumsky(value, format = "s[with {b}]")]
struct OptionalStringValue {
    b: Option<std::string::String>,
}

#[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
#[chumsky(value, format = "{left}.{right}")]
struct StringPair {
    left: String,
    right: String,
}

#[test]
fn value_strings_print_as_escaped_literals() {
    for (value, text) in [
        ("x y", r#""x y""#),
        ("x\"y", r#""x\"y""#),
        ("x\\y\n\t", r#""x\\y\n\t""#),
    ] {
        assert_roundtrip(StringValue { b: value.into() }, &format!("s {text}"));
        assert_roundtrip(
            OptionalStringValue {
                b: Some(value.into()),
            },
            &format!("s with {text}"),
        );
    }
    assert_roundtrip(OptionalStringValue { b: None }, "s");
    assert_roundtrip(
        StringPair {
            left: "m".into(),
            right: "n".into(),
        },
        r#""m"."n""#,
    );
}

#[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
#[chumsky(value, format = "f {value}")]
struct FloatValue {
    value: f64,
}

#[test]
fn whole_float_values_keep_the_decimal_point() {
    assert_roundtrip(FloatValue { value: 1.0 }, "f 1.0");
    assert_roundtrip(FloatValue { value: -2.0 }, "f -2.0");
    assert_roundtrip(FloatValue { value: 1.5 }, "f 1.5");
}

#[test]
fn non_finite_float_values_roundtrip() {
    for (input, printed, expected) in [
        ("f 1.0e999", "f inf", f64::INFINITY),
        ("f -1.0e999", "f -inf", f64::NEG_INFINITY),
    ] {
        let value = parse_ast::<FloatValue>(input).unwrap();
        assert_eq!(value.value, expected);
        assert_roundtrip(value.into_root(), printed);
    }

    let text = FloatValue { value: f64::NAN }.to_string();
    assert_eq!(text, "f nan");
    assert!(parse_ast::<FloatValue>(&text).unwrap().value.is_nan());
}

#[test]
fn non_finite_f32_values_roundtrip() {
    #[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
    #[chumsky(value, format = "f {value}")]
    struct Single {
        value: f32,
    }

    assert_roundtrip(
        Single {
            value: f32::INFINITY,
        },
        "f inf",
    );
    assert_roundtrip(
        Single {
            value: f32::NEG_INFINITY,
        },
        "f -inf",
    );

    let text = Single { value: f32::NAN }.to_string();
    assert_eq!(text, "f NaN");
    assert!(parse_ast::<Single>(&text).unwrap().value.is_nan());
}

#[test]
fn empty_value_enums_implement_display() {
    #[derive(PrettyPrint)]
    #[chumsky(value)]
    enum Empty {}

    fn assert_display<T: std::fmt::Display>() {}
    assert_display::<Empty>();
}

#[test]
fn value_printing_supports_structs_named_ok() {
    #[derive(PrettyPrint)]
    #[chumsky(value, format = "ok {0}")]
    struct Ok(i64);

    assert_eq!(Ok(42).to_string(), "ok 42");
}

#[test]
#[allow(non_upper_case_globals)]
fn constants_named_f_do_not_shadow_the_formatter() {
    #[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
    #[chumsky(value, format = "number {0}")]
    struct Number<const f: usize>(i64);

    assert_roundtrip(Number::<3>(42), "number 42");

    mod with_constant {
        use kirin::prelude::*;

        pub const f: usize = 1;

        #[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
        #[chumsky(value, format = "pair {0}[with {1}]")]
        pub struct Pair(pub i64, pub Option<f64>);

        #[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
        pub enum Unit {
            #[chumsky(format = "unit")]
            Unit,
        }
    }

    assert_eq!(with_constant::f, 1);
    assert_roundtrip(with_constant::Pair(1, Some(2.0)), "pair 1 with 2.0");
    assert_roundtrip(with_constant::Unit::Unit, "unit");
}

#[test]
fn generic_string_parameter_uses_display() {
    #[derive(Clone, Debug, PartialEq, HasParser, PrettyPrint)]
    #[chumsky(value, format = "generic[with {value}]")]
    struct Generic<String> {
        value: Option<String>,
    }

    assert_roundtrip(
        Generic {
            value: Some(42_i64),
        },
        "generic with 42",
    );
}
