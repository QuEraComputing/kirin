use kirin::parsers::{HasParser, NameofSSAValue, StrictList, SymbolName, parse_ast};
use kirin::prelude::*;
use kirin_arith::ArithType;
use kirin_test_utils::roundtrip;
use std::fmt::Debug;

#[derive(Debug, Clone, PartialEq, HasParser)]
enum Stage {
    #[chumsky(format = "a")]
    A,
    #[chumsky(format = "b")]
    B,
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "{stage} v1 {entry}[memory {bytes}]")]
struct Header<'t> {
    stage: Stage,
    entry: SymbolName<'t>,
    bytes: Option<u64>,
}

#[test]
fn record_borrows_source_and_retains_spans() {
    let header = parse_ast::<Header>("a v1 @main memory 4096").unwrap();
    assert_eq!(header.stage, Stage::A);
    assert_eq!(header.entry.name, "main");
    assert_eq!(header.entry.span.into_range(), 5..10);
    assert_eq!(header.bytes, Some(4096));
    assert_eq!(parse_ast::<Header>("b v1 @test").unwrap().bytes, None);
    for invalid in [
        "c v1 @x",
        "a v2 @x",
        "a v1 x",
        "a v1 @x memory",
        "a v1 @x memory -1",
    ] {
        assert!(parse_ast::<Header>(invalid).is_err(), "{invalid}");
    }
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "{name}: {ty}")]
struct Parameter<'t, T: HasParser<'t, Output = T> + Debug + Clone + PartialEq + 't> {
    name: NameofSSAValue<'t>,
    ty: T,
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "({args}) -> ({outputs})")]
struct Signature<'t, T: HasParser<'t, Output = T> + Debug + Clone + PartialEq + 't> {
    #[chumsky(with = StrictList)]
    args: Vec<Parameter<'t, T>>,
    outputs: Vec<T>,
}

#[test]
fn nested_generic_records() {
    let sig = parse_ast::<Signature<Stage>>("(%x: a, %y: b) -> (b, a,)").unwrap();
    assert_eq!(sig.args[0].name.name, "x");
    assert_eq!(sig.args[1].ty, Stage::B);
    assert_eq!(sig.outputs, [Stage::B, Stage::A]);
    assert!(parse_ast::<Signature<Stage>>("(%x: a,) -> ()").is_err());
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value, format = "[{outputs} =] op({args})")]
struct Invocation<'t> {
    #[chumsky(with = StrictList)]
    outputs: Option<Vec<NameofSSAValue<'t>>>,
    #[chumsky(with = StrictList)]
    args: Vec<NameofSSAValue<'t>>,
}

#[test]
fn optional_list_requires_an_element_if_present() {
    let inv = parse_ast::<Invocation>("%x, %y = op(%z)")
        .unwrap()
        .into_root();
    assert_eq!(inv.outputs.unwrap()[1].name, "y");
    assert_eq!(inv.args[0].name, "z");
    assert_eq!(parse_ast::<Invocation>("op()").unwrap().outputs, None);
    for invalid in ["= op()", "%x, = op()", "op(%x,)"] {
        assert!(parse_ast::<Invocation>(invalid).is_err(), "{invalid}");
    }
}

#[derive(Debug, Clone, PartialEq, HasParser)]
#[chumsky(value)]
enum Mode {
    #[chumsky(format = "$default")]
    Default,
    #[chumsky(format = "memory {bytes}")]
    Limit { bytes: u64 },
}

#[test]
fn owned_value_enum_parses_only_the_chosen_variant() {
    assert_eq!(parse_ast::<Mode>("default").unwrap(), Mode::Default);
    assert_eq!(
        parse_ast::<Mode>("memory 32").unwrap(),
        Mode::Limit { bytes: 32 }
    );
    assert!(parse_ast::<Mode>("memory").is_err());
}

// A value record's braces must pair up: a lone `{` would leave the body
// around a statement holding the record unclosed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, HasParser)]
#[chumsky(value, format = "rec {{ {n} }}")]
struct Braced {
    n: u64,
}

#[derive(Debug, Clone, PartialEq, Dialect, HasParser)]
#[kirin(type = ArithType)]
enum Holder {
    #[chumsky(format = "$blk {body}")]
    Blk { body: Block },
    #[chumsky(format = "$hold {record}")]
    Hold { record: Braced },
}

#[test]
fn value_record_with_paired_braces_parses_alone_and_inside_a_body() {
    assert_eq!(parse_ast::<Braced>("rec { 3 }").unwrap().n, 3);
    assert!(parse_ast::<Braced>("rec { 3").is_err());

    let (stage, stmt) = roundtrip::emit_statement::<Holder>(
        "blk block ^b() { hold rec { 3 }; hold rec { 4 }; }",
        &[],
    );
    let Holder::Blk { body } = stmt.definition(&stage) else {
        panic!("expected a block statement");
    };
    let records: Vec<_> = body
        .statements(&stage)
        .map(|stmt| match stmt.definition(&stage) {
            Holder::Hold { record } => record.n,
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(records, [3, 4]);
}
