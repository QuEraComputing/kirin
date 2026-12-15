//! Full operand consumers must see exactly the remaining sequence.
#![cfg(feature = "derive")]

use kirin_ir::{HasArguments, SSAValue, TestSSAValue};

#[derive(HasArguments)]
#[kirin(type = i64, crate = kirin_ir)]
struct Mixed {
    lhs: SSAValue,
    rest: Vec<SSAValue>,
    maybe: Option<SSAValue>,
}

#[derive(HasArguments)]
#[kirin(type = i64, crate = kirin_ir)]
enum Op {
    Empty,
    Pair(SSAValue, SSAValue),
    #[wraps]
    Mixed(Mixed),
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
        for skip in 0..=expected.len() + 1 {
            let mut iter = op.arguments();
            if skip == 1 {
                assert_eq!(iter.next(), expected.first());
            } else if skip > 1 {
                assert_eq!(iter.nth(skip - 1), expected.get(skip - 1));
            }
            let rest = iter.fold(Vec::new(), |mut values, &value| {
                values.push(value);
                values
            });
            assert_eq!(rest, &expected[skip.min(expected.len())..]);
        }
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
