//! Run with cargo bench --bench operand_cost -- 4096 0
#![forbid(unsafe_code)]
mod fixture;
mod kernels;

use fixture::Body;
use kernels::Score;
use kirin::prelude::*;
use std::{hint::black_box, time::Instant};

#[derive(HasArguments)]
#[kirin(type = i64)]
struct Bundle {
    values: Vec<SSAValue>,
}

impl Bundle {
    fn read<const GENERATED: bool>(&self) -> usize {
        let checksum = |v: &SSAValue| Id::from(*v).raw();
        if GENERATED {
            self.arguments().map(checksum).sum()
        } else {
            self.values.iter().map(checksum).sum()
        }
    }
}

#[inline(never)]
fn measure<T>(mut f: impl FnMut() -> T, count: usize) -> u128 {
    let start = Instant::now();
    for _ in 0..count {
        black_box(f());
    }
    start.elapsed().as_nanos()
}

fn pair<T>(name: &str, batch: usize, generated: impl Fn() -> T, hand: impl Fn() -> T) {
    let mut count = 1;
    while measure(&generated, count).min(measure(&hand, count)) < 500_000 && count < 65536 {
        count *= 2;
    }
    for sample in 0..7 {
        let (g, h) = if (sample + batch).is_multiple_of(2) {
            (measure(&generated, count), measure(&hand, count))
        } else {
            let h = measure(&hand, count);
            (measure(&generated, count), h)
        };
        println!("{name},{batch},{sample},{count},{g},{h}");
    }
}

type Kernel = fn(&Body) -> Score;
const WALKS: [(&str, Kernel, Kernel); 7] = [
    (
        "inputs",
        Body::inputs::<true, false, false>,
        Body::inputs::<false, false, false>,
    ),
    (
        "inputs_for_each",
        Body::inputs::<true, false, true>,
        Body::inputs::<false, false, false>,
    ),
    (
        "definitions_for_each",
        Body::inputs::<true, true, true>,
        Body::inputs::<false, true, false>,
    ),
    ("outputs", Body::outputs::<true>, Body::outputs::<false>),
    ("dispatch", Body::dispatch::<true>, Body::dispatch::<false>),
    ("blocks", Body::blocks::<true>, Body::blocks::<false>),
    (
        "definitions",
        Body::inputs::<true, true, false>,
        Body::inputs::<false, true, false>,
    ),
];

fn main() {
    let args: Vec<_> = std::env::args()
        .skip(1)
        .filter(|a| a != "--bench" && a != "--test")
        .collect();
    let n = args.first().map_or(4096, |s| s.parse().unwrap());
    let batch = args.get(1).map_or(0, |s| s.parse().unwrap());
    assert!(n > 0 && n % 16 == 0);
    if let Some(mode) = args.get(2) {
        // Exit with the fixture alive for a separate allocator snapshot.
        let case = &args[3];
        let body = match mode.as_str() {
            "base" => std::process::exit(0),
            "auto" => Body::build::<true>(case, n),
            "hand" => Body::build::<false>(case, n),
            _ => panic!("unknown snapshot mode"),
        };
        for _ in 0..args[4].parse::<usize>().unwrap() {
            for (_, g, h) in WALKS {
                let kernel = if mode == "auto" { g } else { h };
                black_box(kernel(black_box(&body)));
            }
        }
        black_box(&body);
        std::process::exit(0);
    }
    println!("case,kernel,batch,sample,repeats,generated_ns,hand_ns");
    let cases = ["chain", "mixed", "cfg", "dag"];
    for i in 0..cases.len() {
        let case = cases[(batch + i) % cases.len()];
        let body = Body::build::<true>(case, n);
        body.check(&Body::build::<false>(case, n), n);
        for j in 0..WALKS.len() {
            let (name, g, h) = WALKS[(batch + j) % WALKS.len()];
            assert_eq!(g(&body), h(&body), "{case} {name}");
            pair(
                &format!("{case},{name}"),
                batch,
                || g(black_box(&body)),
                || h(black_box(&body)),
            );
        }
        if case == "chain" {
            pair(
                "chain,build",
                batch,
                || Body::build::<true>(case, black_box(n)),
                || Body::build::<false>(case, black_box(n)),
            );
        }
    }
    for len in [0, 1, 4, 16] {
        let bundle = Bundle {
            values: (1..=len).map(|i| TestSSAValue(i).into()).collect(),
        };
        assert_eq!(bundle.read::<true>(), bundle.read::<false>());
        pair(
            &format!("vec{len},container"),
            batch,
            || black_box(&bundle).read::<true>(),
            || black_box(&bundle).read::<false>(),
        );
    }
}
