//! Runs in `cargo test`: the benchmark's controls must stay equivalent to
//! the generated paths they are timed against.
#![forbid(unsafe_code)]
mod fixture;
mod kernels;

use fixture::{Body, Builder, Extra, Flow, Math, Op};
use kernels::{Bundle, WALKS};
use kirin::prelude::*;

const N: usize = 32;

#[test]
fn fixtures_and_kernels_agree() {
    for case in ["chain", "mixed", "cfg", "dag"] {
        let body = Body::build::<true>(case, N);
        body.check(&Body::build::<false>(case, N), N);
        for (name, subject, control) in WALKS {
            assert_eq!(subject(&body), control(&body), "{case} {name}");
        }
    }
}

#[test]
fn add_builders_agree() {
    let ops = |stage: &Builder| -> Vec<Op> {
        stage
            .statement_arena()
            .iter()
            .map(|s| s.definition().clone())
            .collect()
    };
    let generated = ops(&Body::adds::<true>(N));
    assert_eq!(generated, ops(&Body::adds::<false>(N)));
    assert_eq!(generated.len(), N);
}

// The controls name every variant, not only those the fixture builds.
// The hidden `__Phantom` variants are never constructed.
#[test]
fn controls_cover_every_variant() {
    let v = |i: usize| -> SSAValue { TestSSAValue(i).into() };
    let r = |i: usize| -> ResultValue { TestSSAValue(i).into() };
    let target = || Successor::from(Id::from(TestSSAValue(0)));
    let ops = [
        Op::Math(Math::Add {
            lhs: v(1),
            rhs: v(2),
            result: r(3),
        }),
        Op::Math(Math::Sub {
            lhs: v(1),
            rhs: v(2),
            result: r(3),
        }),
        Op::Math(Math::Mul {
            lhs: v(1),
            rhs: v(2),
            result: r(3),
        }),
        Op::Math(Math::Div {
            lhs: v(1),
            rhs: v(2),
            result: r(3),
        }),
        Op::Math(Math::Rem {
            lhs: v(1),
            rhs: v(2),
            result: r(3),
        }),
        Op::Math(Math::Neg {
            operand: v(1),
            result: r(3),
        }),
        Op::Flow(Flow::Branch {
            target: target(),
            args: vec![v(1), v(2)],
        }),
        Op::Flow(Flow::ConditionalBranch {
            condition: v(1),
            true_target: target(),
            true_args: vec![v(2), v(3)],
            false_target: target(),
            false_args: vec![v(4)],
        }),
        Op::Extra(Extra::Literal(7, r(3))),
        Op::Extra(Extra::Call(vec![v(1), v(2), v(4)], r(3))),
        Op::Extra(Extra::Return(v(1))),
    ];
    for op in &ops {
        op.check_controls();
    }
}

#[test]
fn container_reads_agree() {
    for len in [0, 1, 4, 16] {
        let bundle = Bundle {
            values: (1..=len).map(|i| TestSSAValue(i).into()).collect(),
        };
        assert_eq!(bundle.read::<true>(), bundle.read::<false>());
    }
}
