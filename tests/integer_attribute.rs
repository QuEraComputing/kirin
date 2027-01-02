use kirin::parsers::{HasParser, parse_ast};

#[derive(Clone, Debug, PartialEq, HasParser)]
#[chumsky(value, format = "take {count} items")]
struct UnsignedTake {
    count: u8,
}

#[derive(Clone, Debug, PartialEq, HasParser)]
#[chumsky(value, format = "take {count} items")]
struct SignedTake {
    count: i8,
}

#[test]
fn present_unsigned_integer_is_not_eof() {
    assert_eq!(
        parse_ast::<UnsignedTake>("take 255 items").unwrap().count,
        255
    );
    let input = "take 256 items";
    let errors = parse_ast::<UnsignedTake>(input).unwrap_err();
    let error = &errors[0];
    assert_eq!(&input[error.span.into_range()], "256");
    assert_eq!(error.message, "invalid u8 literal: 256");
}

#[test]
fn present_signed_integer_is_not_eof() {
    assert_eq!(
        parse_ast::<SignedTake>("take 127 items").unwrap().count,
        127
    );
    let input = "take 128 items";
    let errors = parse_ast::<SignedTake>(input).unwrap_err();
    let error = &errors[0];
    assert_eq!(&input[error.span.into_range()], "128");
    assert_eq!(error.message, "invalid i8 literal: 128");
}
