use kirin_chumsky::{
    HasParser, Token, TokenBatch, any_identifier,
    chumsky::{Parser, input::Stream},
};

#[test]
fn mixed_records_keep_local_spans_and_boundaries() {
    let mut batch = TokenBatch::new();
    let text = String::from("after");
    batch.push(4, [Token::Int("21")]);
    batch.push(5, []);
    batch.push(7, [Token::Identifier("too"), Token::Identifier("many")]);
    batch.push(8, [Token::Identifier(&text)]);
    assert_eq!(batch.token_count(), 4);

    let number = u32::parser();
    let name = any_identifier();
    let mut records = batch.records();
    assert_eq!(records.len(), 4);
    let (&line, first) = records.next().unwrap();
    assert_eq!((line, number.parse(first).unwrap()), (4, 21));
    for (expected_line, span) in [(5, 0..0), (7, 1..2)] {
        let (&line, tokens) = records.next().unwrap();
        assert_eq!(line, expected_line);
        assert_eq!(
            name.parse(tokens).into_errors()[0].span().into_range(),
            span
        );
    }
    let (&line, last) = records.next().unwrap();
    let last = name.parse(last).unwrap();
    assert_eq!(
        (line, last.value, last.span.into_range()),
        (8, "after", 0..1)
    );
    assert!(records.next().is_none());
}

#[test]
fn clear_and_refill_after_early_exit() {
    let mut batch = TokenBatch::default();
    batch.push("long", std::iter::repeat_n(Token::Int("4"), 2048));
    batch.push("unused", [Token::Int("0")]);
    let (_, tokens) = batch.records().next().unwrap();
    assert_eq!(tokens.len(), 2048);
    let expected = u32::parser()
        .parse(Stream::from_iter(tokens.iter().cloned()))
        .into_errors();
    assert_eq!(u32::parser().parse(tokens).into_errors(), expected);

    batch.clear();
    assert_eq!(batch.token_count(), 0);
    assert_eq!(batch.records().len(), 0);
    batch.push("new", [Token::Int("42")]);
    let (&key, row) = batch.records().next().unwrap();
    assert_eq!((key, u32::parser().parse(row).unwrap()), ("new", 42));
}
