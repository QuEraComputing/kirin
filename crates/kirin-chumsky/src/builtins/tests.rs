use crate::traits::HasParser;

fn parse_with<T: HasParser<'static>>(input: &'static str) -> Result<T::Output, ()> {
    kirin_test_utils::parse_tokens!(input, T::parser()).map_err(|_| ())
}

#[test]
fn test_parse_i32() {
    assert_eq!(parse_with::<i32>("42"), Ok(42));
    assert_eq!(parse_with::<i32>("-123"), Ok(-123));
    assert_eq!(parse_with::<i32>("0"), Ok(0));
}

#[test]
fn test_parse_u32() {
    assert_eq!(parse_with::<u32>("42"), Ok(42));
    assert_eq!(parse_with::<u32>("0"), Ok(0));
    // Negative should fail for unsigned
    assert!(parse_with::<u32>("-1").is_err());
}

#[test]
fn test_parse_u64_hex() {
    assert_eq!(parse_with::<u64>("0xff"), Ok(255));
    assert_eq!(parse_with::<u64>("0xDEADBEEF"), Ok(0xDEADBEEF));
}

#[test]
fn test_parse_f64() {
    assert_eq!(parse_with::<f64>("1.23"), Ok(1.23));
    assert_eq!(parse_with::<f64>("1"), Ok(1.0));
    assert_eq!(parse_with::<f64>("-2.5"), Ok(-2.5));
}

#[test]
fn test_parse_bool() {
    assert_eq!(parse_with::<bool>("true"), Ok(true));
    assert_eq!(parse_with::<bool>("false"), Ok(false));
}

#[test]
fn borrowed_identifiers_accept_only_bare_names() {
    use chumsky::Parser;
    use kirin_test_utils::parser::token_stream;

    let source = String::from("wire");
    let name = <&str>::parser().parse(token_stream(&source)).unwrap();
    assert_eq!(name, source);

    for input in [r#""wire""#, "%wire", "@wire", "123"] {
        let errors = <&str>::parser().parse(token_stream(input)).into_errors();
        assert_eq!(errors[0].span().into_range(), 0..input.len());
        assert!(errors[0].to_string().contains("identifier"));
    }
}

#[test]
fn test_parse_string() {
    assert_eq!(parse_with::<String>("hello"), Ok("hello".to_string()));
    assert_eq!(parse_with::<String>("\"quoted\""), Ok("quoted".to_string()));
    assert_eq!(parse_with::<String>("\"a\r\nb\""), Ok("a\r\nb".to_string()));
}

#[test]
fn test_reject_invalid_string_escapes() {
    for input in [
        r#""\b""#,
        r#""\f""#,
        r#""\q""#,
        r#""\u{}""#,
        r#""\u{xyz}""#,
        r#""\u{0000000}""#,
        r#""\u{d800}""#,
        r#""\u{110000}""#,
    ] {
        assert!(parse_with::<String>(input).is_err(), "accepted {input}");
    }
}

// === Additional integer type tests ===

#[test]
fn test_parse_i8() {
    assert_eq!(parse_with::<i8>("127"), Ok(127));
    assert_eq!(parse_with::<i8>("-128"), Ok(-128));
    assert_eq!(parse_with::<i8>("0"), Ok(0));
}

#[test]
fn test_parse_i8_overflow() {
    assert!(parse_with::<i8>("128").is_err());
    assert!(parse_with::<i8>("-129").is_err());
}

#[test]
fn test_parse_i16() {
    assert_eq!(parse_with::<i16>("32767"), Ok(32767));
    assert_eq!(parse_with::<i16>("-32768"), Ok(-32768));
}

#[test]
fn test_parse_i64() {
    assert_eq!(parse_with::<i64>("9223372036854775807"), Ok(i64::MAX));
    assert_eq!(parse_with::<i64>("-1"), Ok(-1));
}

#[test]
fn test_parse_isize() {
    assert_eq!(parse_with::<isize>("42"), Ok(42));
    assert_eq!(parse_with::<isize>("-42"), Ok(-42));
}

#[test]
fn test_parse_u8() {
    assert_eq!(parse_with::<u8>("255"), Ok(255));
    assert_eq!(parse_with::<u8>("0"), Ok(0));
}

#[test]
fn test_parse_u8_overflow() {
    assert!(parse_with::<u8>("256").is_err());
}

#[test]
fn test_parse_u16() {
    assert_eq!(parse_with::<u16>("65535"), Ok(65535));
    assert_eq!(parse_with::<u16>("0"), Ok(0));
}

#[test]
fn test_parse_usize() {
    assert_eq!(parse_with::<usize>("12345"), Ok(12345));
}

#[test]
fn test_parse_f32() {
    assert_eq!(parse_with::<f32>("1.5"), Ok(1.5f32));
    assert_eq!(parse_with::<f32>("0"), Ok(0.0f32));
}

#[test]
fn test_parse_i32_overflow() {
    assert!(parse_with::<i32>("2147483648").is_err());
}

#[test]
fn test_parse_u32_overflow() {
    assert!(parse_with::<u32>("4294967296").is_err());
}

// === Signature tests ===

use kirin_ir::Signature;

#[test]
fn test_parse_signature_two_params() {
    assert_eq!(
        parse_with::<Signature<i32>>("(1, 2) -> 3"),
        Ok(Signature::new().takes([1, 2]).returns(3))
    );
}

#[test]
fn test_parse_signature_zero_params() {
    assert_eq!(
        parse_with::<Signature<i32>>("() -> 42"),
        Ok(Signature::new().returns(42))
    );
}

#[test]
fn test_parse_signature_single_param() {
    assert_eq!(
        parse_with::<Signature<i32>>("(1) -> 2"),
        Ok(Signature::new().takes([1]).returns(2))
    );
}

#[test]
fn test_signature_display() {
    let sig = Signature::new().takes([1, 2]).returns(3);
    assert_eq!(format!("{}", sig), "(1, 2) -> 3");
}

#[test]
fn test_signature_display_empty_params() {
    let sig: Signature<i32> = Signature::new().returns(42);
    assert_eq!(format!("{}", sig), "() -> 42");
}

#[test]
fn test_signature_returns_roundtrip() {
    for (text, rets) in [
        ("(1) -> 2", vec![2]),
        ("(1) -> 2, 3", vec![2, 3]),
        ("(1)", vec![]),
    ] {
        let sig = parse_with::<Signature<i32>>(text).unwrap();
        assert_eq!(sig, Signature::new().takes([1]).returns_each(rets));
        assert_eq!(sig.to_string(), text);
    }
}
