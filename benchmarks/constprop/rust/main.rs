//! Constant-propagation benchmark; see benchmarks/constprop/README.md.
use std::{hint::black_box, io::Read, time::Instant};

use kirin::prelude::*;
use kirin_constprop::{ConstProp, ConstPropSummaryKey, ConstPropValue};
use kirin_interpreter::{AnalysisResults, ForwardEval, InterpreterError, expect_single};
use serde::Deserialize;
use serde_json::{Value, json};

#[allow(dead_code)]
#[path = "../../common/rust/mod.rs"]
mod common;
use common::{BenchmarkLanguage, workload};

type IR = Program<StageInfo<BenchmarkLanguage>>;
type V = ConstPropValue<i64>;
type Results = AnalysisResults<ConstPropSummaryKey<i64>, SSAValue, V, ForwardEval>;

/// An abstract argument tuple; `null` is an unknown (top) argument.
#[derive(Deserialize)]
struct Input {
    x: Option<i64>,
    y: Option<i64>,
    outer: Option<bool>,
    inner: Option<bool>,
}

#[derive(Deserialize)]
struct Request {
    family: String,
    size: usize,
    warmups: usize,
    repeats: usize,
    check: Vec<Input>,
    time: Vec<Input>,
}

impl Input {
    fn args(&self) -> [V; 4] {
        let int = |v: Option<i64>| v.map_or(V::Top, V::Const);
        let bool = |v: Option<bool>| v.map_or(V::Top, |b| V::Const(i64::from(b)));
        [int(self.x), int(self.y), bool(self.outer), bool(self.inner)]
    }
}

fn project(result: Result<Results, InterpreterError>) -> Value {
    let result = result.and_then(|results| match results.response(results.root()) {
        Some(values) => expect_single::<V, InterpreterError>(values),
        None => Ok(V::Bottom),
    });
    match result {
        Ok(V::Const(c)) => json!(c),
        Ok(V::Top) => json!("top"),
        Ok(V::Bottom) => json!("bottom"),
        Ok(_) => json!("other"),
        Err(_) => json!("error"),
    }
}

fn main() {
    let mut request = String::new();
    std::io::stdin().read_to_string(&mut request).unwrap();
    let request: Request = serde_json::from_str(&request).unwrap();
    let mut ir = IR::new();
    ir.parse(&workload::workload(&request.family, request.size))
        .expect("generated workload parses");
    // The owned results keep the fact store alive until after timing stops.
    let analyze = |args: [V; 4]| {
        ConstProp::<_, i64, InterpreterError>::new(&ir).analyze_by_name("test", "benchmark", args)
    };
    let check: Vec<_> = request
        .check
        .iter()
        .map(|input| project(analyze(input.args())))
        .collect();
    let time: Vec<_> = request
        .time
        .iter()
        .map(|input| {
            let result = project(analyze(input.args()));
            for _ in 0..request.warmups {
                drop(black_box(analyze(input.args())));
            }
            let samples: Vec<_> = (0..request.repeats)
                .map(|_| {
                    let args = input.args();
                    let start = Instant::now();
                    let output = black_box(analyze(args));
                    let elapsed = start.elapsed().as_secs_f64();
                    drop(output);
                    elapsed
                })
                .collect();
            json!({"result": result, "samples_seconds": samples})
        })
        .collect();
    println!("{}", json!({"check": check, "time": time}));
}

#[cfg(test)]
mod tests;
