//! Derived field iterators: full consumers and size hints must see exactly
//! the remaining sequence, for every field kind.
#![cfg(feature = "derive")]

mod common;

use kirin_ir::{
    HasArguments, HasArgumentsMut, HasResults, HasSuccessors, ResultValue, SSAValue, Successor,
    TestSSAValue,
};

#[derive(HasArguments, HasArgumentsMut)]
#[kirin(type = i64, crate = kirin_ir)]
struct Mixed {
    lhs: SSAValue,
    rest: Vec<SSAValue>,
    maybe: Option<SSAValue>,
}

#[derive(HasArguments, HasArgumentsMut)]
#[kirin(type = i64, crate = kirin_ir)]
enum Op {
    Empty,
    Pair(SSAValue, SSAValue),
    #[wraps]
    Mixed(Mixed),
}

#[derive(HasResults, HasSuccessors)]
#[kirin(type = i64, crate = kirin_ir)]
struct Branch {
    out: ResultValue,
    extra: Vec<ResultValue>,
    then_: Successor,
    others: Vec<Successor>,
}

#[derive(HasResults, HasSuccessors)]
#[kirin(type = i64, crate = kirin_ir)]
enum Term {
    Stop,
    #[wraps]
    Branch(Branch),
}

/// Consume `skip` items with `next` or `nth`, then check that `size_hint`
/// and `fold` both describe exactly the rest of `expected`.
fn check_remaining<'a, T, I>(make: impl Fn() -> I, expected: &[T])
where
    T: Copy + PartialEq + std::fmt::Debug + 'a,
    I: Iterator<Item = &'a T>,
{
    for skip in 0..=expected.len() + 1 {
        let mut iter = make();
        if skip == 1 {
            assert_eq!(iter.next(), expected.first());
        } else if skip > 1 {
            assert_eq!(iter.nth(skip - 1), expected.get(skip - 1));
        }
        let rest = &expected[skip.min(expected.len())..];
        assert_eq!(iter.size_hint(), (rest.len(), Some(rest.len())));
        let folded = iter.fold(Vec::new(), |mut values, &value| {
            values.push(value);
            values
        });
        assert_eq!(folded, rest);
    }
}

#[test]
fn argument_fold_preserves_order_and_partial_consumption() {
    let [x, y, z] = [0, 1, 2].map(|n| SSAValue::from(TestSSAValue(n)));
    for (op, expected) in [
        (Op::Empty, vec![]),
        (Op::Pair(x, x), vec![x, x]),
        (
            Op::Mixed(Mixed {
                lhs: x,
                rest: vec![y, z],
                maybe: Some(x),
            }),
            vec![x, y, z, x],
        ),
        (
            Op::Mixed(Mixed {
                lhs: y,
                rest: vec![],
                maybe: None,
            }),
            vec![y],
        ),
    ] {
        check_remaining(|| op.arguments(), &expected);
    }
}

#[test]
fn mutable_argument_fold_visits_every_operand() {
    let [x, y, z] = [0, 1, 2].map(|n| SSAValue::from(TestSSAValue(n)));
    let mut op = Op::Mixed(Mixed {
        lhs: x,
        rest: vec![y, x],
        maybe: Some(y),
    });
    let mut iter = op.arguments_mut();
    assert_eq!(iter.size_hint(), (4, Some(4)));
    iter.next();
    iter.for_each(|value| *value = z);
    assert_eq!(op.arguments().copied().collect::<Vec<_>>(), [x, z, z, z]);
}

#[test]
fn result_and_successor_folds_preserve_partial_consumption() {
    let [r0, r1, r2] = [3, 4, 5].map(|n| ResultValue::from(TestSSAValue(n)));
    let mut stage = common::new_stage();
    let [a, b] = [(), ()].map(|_| Successor::from_block(stage.block().new()));
    for (term, results, successors) in [
        (Term::Stop, vec![], vec![]),
        (
            Term::Branch(Branch {
                out: r0,
                extra: vec![r1, r2],
                then_: a,
                others: vec![b, a],
            }),
            vec![r0, r1, r2],
            vec![a, b, a],
        ),
    ] {
        check_remaining(|| term.results(), &results);
        check_remaining(|| term.successors(), &successors);
    }
}

#[test]
fn argument_fold_works_with_generic_wrappers() {
    #[derive(HasArguments)]
    #[kirin(type = i64, crate = kirin_ir)]
    #[wraps]
    struct Wrapper<__KirinAcc: for<'v> HasArguments<'v>>(__KirinAcc);

    let [x, y] = [0, 1].map(|n| SSAValue::from(TestSSAValue(n)));
    let op = Wrapper(Op::Pair(x, y));
    let mut values = Vec::new();
    op.arguments().for_each(|&arg| values.push(arg));
    assert_eq!(values, [x, y]);
}
