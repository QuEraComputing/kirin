//! `HasArgumentFields` and `HasResultFields`: a statement's arguments and
//! results, one entry per field.
#![cfg(feature = "derive")]

mod common;

use common::TestType;
use kirin_ir::*;

#[derive(Clone, Debug, PartialEq, Dialect)]
#[kirin(type = TestType, crate = kirin_ir)]
struct Mixed {
    lhs: SSAValue,
    rest: Vec<SSAValue>,
    maybe: Option<SSAValue>,
    out: ResultValue,
    outs: Vec<ResultValue>,
}

#[derive(Clone, Debug, PartialEq, Dialect)]
#[kirin(type = TestType, crate = kirin_ir)]
enum Language {
    Pair(SSAValue, SSAValue, ResultValue),
    Empty,
    #[wraps]
    Mixed(Mixed),
}

fn ssa(n: usize) -> SSAValue {
    TestSSAValue(n).into()
}

fn result(n: usize) -> ResultValue {
    ssa(n).into()
}

fn mixed(maybe: Option<SSAValue>) -> Mixed {
    Mixed {
        lhs: ssa(0),
        rest: vec![ssa(1), ssa(2)],
        maybe,
        out: result(10),
        outs: vec![result(11), result(12)],
    }
}

/// The values of `fields`, concatenated.
fn flatten<'a, V: Copy + 'a>(fields: impl Iterator<Item = ValueField<'a, V>>) -> Vec<V> {
    fields.flat_map(|field| field.values()).copied().collect()
}

#[test]
fn each_field_is_one_entry() {
    let op = mixed(Some(ssa(3)));
    assert_eq!(
        op.argument_fields().collect::<Vec<_>>(),
        vec![
            ValueField::Single(&ssa(0)),
            ValueField::Multiple(&[ssa(1), ssa(2)]),
            ValueField::Multiple(&[ssa(3)]),
        ]
    );
    assert_eq!(
        op.result_fields().collect::<Vec<_>>(),
        vec![
            ValueField::Single(&result(10)),
            ValueField::Multiple(&[result(11), result(12)]),
        ]
    );
}

#[test]
fn an_absent_option_is_an_empty_list() {
    let op = mixed(None);
    assert_eq!(op.argument_fields().nth(2), Some(ValueField::Multiple(&[])));
}

#[test]
fn fields_flatten_to_arguments_and_results() {
    for op in [mixed(Some(ssa(3))), mixed(None)] {
        let arguments: Vec<_> = op.arguments().copied().collect();
        let results: Vec<_> = op.results().copied().collect();
        assert_eq!(flatten(op.argument_fields()), arguments);
        assert_eq!(flatten(op.result_fields()), results);
    }
}

#[test]
fn tuple_fields_and_wrappers_are_grouped_too() {
    let pair = Language::Pair(ssa(0), ssa(1), result(2));
    assert_eq!(
        pair.argument_fields().collect::<Vec<_>>(),
        vec![ValueField::Single(&ssa(0)), ValueField::Single(&ssa(1))]
    );
    assert_eq!(
        pair.result_fields().collect::<Vec<_>>(),
        vec![ValueField::Single(&result(2))]
    );

    assert_eq!(Language::Empty.argument_fields().count(), 0);
    assert_eq!(Language::Empty.result_fields().count(), 0);

    let wrapped = Language::Mixed(mixed(None));
    assert!(wrapped.argument_fields().eq(mixed(None).argument_fields()));
    assert!(wrapped.result_fields().eq(mixed(None).result_fields()));
}
