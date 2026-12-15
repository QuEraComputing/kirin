//! Compare generated wrapper delegation and a manual match on the same storage.
//! From the workspace root:
//! cargo +1.98.0 build -p kirin-ir --release --locked
//! rustc +1.98.0 --edition=2024 -O --extern kirin_ir=target/release/libkirin_ir.rlib \
//!   -L dependency=target/release/deps benchmarks/boxed_wrappers/main.rs -o target/boxed-walk
//! target/boxed-walk 2000
//! Each line reports total nanoseconds for generated and manual traversal,
//! respectively. Recompile with `--cfg inline_pair` for the inline control.
//! Use 0 rounds to count setup allocations separately from traversal.

use kirin_ir::{HasArguments, HasArgumentsMut, Id, SSAValue, TestSSAValue};
use std::{hint::black_box, time::Instant};

#[derive(HasArguments, HasArgumentsMut)]
#[kirin(type = i64, crate = kirin_ir)]
struct Pair {
    lhs: SSAValue,
    rhs: SSAValue,
}

#[derive(HasArguments, HasArgumentsMut)]
#[kirin(type = i64, crate = kirin_ir)]
struct Single {
    arg: SSAValue,
}

#[derive(HasArguments, HasArgumentsMut)]
#[kirin(type = i64, crate = kirin_ir)]
#[wraps]
enum Op {
    #[cfg(inline_pair)]
    Add(Pair),
    #[cfg(not(inline_pair))]
    Add(Box<Pair>),
    Neg(Single),
}

fn sum<'a>(args: impl Iterator<Item = &'a SSAValue>) -> usize {
    args.map(|value| Id::from(*value).raw()).sum()
}

fn derived(ops: &[Op]) -> usize {
    ops.iter().map(|op| sum(op.arguments())).sum()
}

fn manual(ops: &[Op]) -> usize {
    ops.iter()
        .map(|op| match op {
            Op::Add(pair) => sum(pair.arguments()),
            Op::Neg(single) => sum(single.arguments()),
        })
        .sum()
}

fn main() {
    const N: usize = 4096;
    let rounds: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    let mut ops: Vec<_> = (0..N)
        .map(|i| {
            let arg = TestSSAValue(i).into();
            if i % 2 == 0 {
                Op::Add(
                    Pair {
                        lhs: arg,
                        rhs: TestSSAValue(i + 1).into(),
                    }
                    .into(),
                )
            } else {
                Op::Neg(Single { arg })
            }
        })
        .collect();

    let expected = (0..N).sum::<usize>() + (1..N).step_by(2).sum::<usize>();
    for sample in 0..10 {
        let mut times = [0; 2];
        for index in [sample % 2, 1 - sample % 2] {
            let walk = [derived, manual][index];
            let start = Instant::now();
            for _ in 0..rounds {
                assert_eq!(black_box(walk(black_box(&ops))), expected);
            }
            times[index] = start.elapsed().as_nanos();
        }
        println!("{} {}", times[0], times[1]);
    }

    // Include mutable delegation in the allocation count, outside timed walks.
    for i in 0..rounds {
        for op in black_box(&mut ops) {
            *op.arguments_mut().next().unwrap() = TestSSAValue(i).into();
        }
    }
    if rounds > 0 {
        assert_eq!(
            derived(&ops),
            N * (rounds - 1) + (1..N).step_by(2).sum::<usize>()
        );
    }
}
