//! Reverse-use layout benchmark: times value creation, operand edits and use
//! reads on one block holding a chain of `size` additions. Run it once per layout and
//! compare; see `benchmarks/reverse_uses/README.md`.
use std::hint::black_box;
use std::time::{Duration, Instant};

use kirin::ir::{
    BuilderStageInfo, GetInfo, InsertionPoint, Rewriter, SSAValue, StageInfo, Statement,
};
use kirin_arith::{Arith, ArithType};
use kirin_test_languages::ArithFunctionLanguage as Lang;

struct Workload {
    stage: StageInfo<Lang>,
    x: SSAValue,
    y: SSAValue,
    adds: Vec<Statement>,
    /// `results[i]` is the result of `adds[i]`.
    results: Vec<SSAValue>,
}

fn workload(size: usize) -> Workload {
    let mut builder = BuilderStageInfo::<Lang>::default();
    let x = builder.block_argument().index(0);
    // `r[i] = r[i - 1] + x`, so every list but `x`'s stays short.
    let mut adds = Vec::with_capacity(size);
    let mut results = Vec::with_capacity(size);
    let mut prev: SSAValue = x.into();
    for _ in 0..size {
        let add = Arith::<ArithType>::op_add(&mut builder, prev, x);
        prev = add.result.into();
        adds.push(add.id);
        results.push(prev);
    }
    let mut block = builder
        .block()
        .argument(ArithType::I64)
        .argument(ArithType::I64);
    for &stmt in &adds {
        block = block.stmt(stmt);
    }
    let block = block.new();
    let stage = builder.finalize().expect("workload finalizes");
    let args = block.expect_info(&stage).arguments();
    Workload {
        x: args[0].into(),
        y: args[1].into(),
        stage,
        adds,
        results,
    }
}

/// Allocate `size` results and insert one addition per result.
fn create_values(w: &mut Workload) {
    let anchor = w.adds[0];
    let mut rw = Rewriter::new(&mut w.stage);
    for _ in 0..w.adds.len() {
        let result = rw.new_result(ArithType::I64);
        let add = Lang::Arith(Arith::Add {
            lhs: w.results[0],
            rhs: w.y,
            result,
        });
        rw.create(InsertionPoint::Before(anchor), add).unwrap();
    }
}

/// Allocate `size` detached single-argument blocks; the rewriter tombstones
/// them when it drops.
fn create_block_arguments(w: &mut Workload) {
    let mut rw = Rewriter::new(&mut w.stage);
    for _ in 0..w.adds.len() {
        black_box(rw.new_block([ArithType::I64]));
    }
}

/// Point every chained first operand two links back, then restore it.
fn edit_and_undo(w: &mut Workload) {
    let mut rw = Rewriter::new(&mut w.stage);
    for i in 2..w.adds.len() {
        rw.replace_operand(w.adds[i], 0, w.results[i - 2]).unwrap();
    }
    for i in 2..w.adds.len() {
        rw.replace_operand(w.adds[i], 0, w.results[i - 1]).unwrap();
    }
}

/// Count the uses of every value: the arguments and each result.
fn read_uses(w: &mut Workload) {
    let mut total = w.stage.uses(w.x).len() + w.stage.uses(w.y).len();
    for &value in &w.results {
        total += w.stage.uses(value).len();
    }
    black_box(total);
}

fn median(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    samples[samples.len() / 2]
}

fn main() {
    let mut size = 100_000;
    let mut repeats = 15;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = args.next().expect("every option takes a value");
        match arg.as_str() {
            "--size" => size = value.parse().expect("--size takes a count"),
            "--repeats" => repeats = value.parse().expect("--repeats takes a count"),
            other => panic!("unknown option {other}"),
        }
    }
    let layout = if cfg!(feature = "dense-uses") {
        "dense"
    } else {
        "inline"
    };
    let base = workload(size);
    let cases: [(&str, fn(&mut Workload)); 4] = [
        ("create_values", create_values),
        ("create_block_arguments", create_block_arguments),
        ("edit_and_undo", edit_and_undo),
        ("read_uses", read_uses),
    ];
    println!("layout={layout} size={size} repeats={repeats}");
    for (name, case) in cases {
        let samples = (0..repeats)
            .map(|_| {
                let mut w = Workload {
                    stage: base.stage.clone(),
                    x: base.x,
                    y: base.y,
                    adds: base.adds.clone(),
                    results: base.results.clone(),
                };
                let start = Instant::now();
                case(&mut w);
                let elapsed = start.elapsed();
                black_box(w);
                elapsed
            })
            .collect();
        println!("{name:<24} median {:>12.3?}", median(samples));
    }
}
