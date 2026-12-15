//! cargo run --release -p kirin-test-languages --features field-container-language --example structural_operands
//! Paired medians for scanning the same operands and results. No construction or SSA lookups timed.
use std::hint::black_box;
use std::time::Instant;

use kirin_ir::{HasArguments, HasResults, Id, ResultValue, SSAValue, TestSSAValue};
use kirin_test_languages::{Inputs, StructuralLists as Op};

fn direct(op: &Op) -> (&[SSAValue], &[ResultValue]) {
    match op {
        Op::Pair { args, outputs } => (args, outputs),
        Op::Inline { args, outputs } => (args, outputs),
        Op::Custom { args, outputs } => (args.as_ref(), outputs),
        Op::Boxed { args, outputs } => (args, &outputs[..]),
        Op::Single { args, outputs } => (std::slice::from_ref(args), std::slice::from_ref(outputs)),
    }
}

#[inline(never)]
fn scan<const DERIVED: bool>(ops: &[Op]) -> (usize, usize) {
    let mut checksum = 0;
    let mut count = 0;
    for op in ops {
        if DERIVED {
            for v in op.arguments() {
                checksum += Id::from(*v).raw();
                count += 1;
            }
            for v in op.results() {
                checksum += Id::from(*v).raw();
                count += 1;
            }
        } else {
            let (args, outputs) = direct(op);
            for v in args {
                checksum += Id::from(*v).raw();
                count += 1;
            }
            for v in outputs {
                checksum += Id::from(*v).raw();
                count += 1;
            }
        }
    }
    (count, checksum)
}

fn main() {
    const N: usize = 4096;
    const PASSES: usize = 128;
    for (index, name) in ["array", "inline", "custom", "boxed"].iter().enumerate() {
        let ops: Vec<_> = (0..N)
            .map(|i| {
                let args = [TestSSAValue(i).into(), TestSSAValue(i + 1).into()];
                let outputs = [TestSSAValue(i + 2).into(), TestSSAValue(i + 3).into()];
                match index {
                    0 => Op::Pair { args, outputs },
                    1 => Op::Inline {
                        args: args.into(),
                        outputs: outputs.into(),
                    },
                    2 => Op::Custom {
                        args: Inputs(args.into()),
                        outputs: outputs.into(),
                    },
                    _ => Op::Boxed {
                        args: args.into(),
                        outputs: outputs.into(),
                    },
                }
            })
            .collect();
        let expected = (4 * N, 2 * N * (N + 2));
        let mut samples = [[0u128; 12]; 2];
        let kernels = [scan::<false>, scan::<true>];
        for f in kernels {
            assert_eq!(f(&ops), expected);
        }
        for i in 0..12 {
            for j in [i % 2, 1 - i % 2] {
                let f = kernels[j];
                let start = Instant::now();
                for _ in 0..PASSES {
                    black_box(f(black_box(&ops)));
                }
                samples[j][i] = start.elapsed().as_nanos();
            }
        }
        let [direct, generated] = samples.map(|mut s| {
            s.sort_unstable();
            (s[5] + s[6]) as f64 / (2 * PASSES) as f64 / 1000.0
        });
        println!(
            "{name} over {N} operations, direct {direct:.2} us, derived {generated:.2} us, checksum {expected:?}"
        );
    }
}
