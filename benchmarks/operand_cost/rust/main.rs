//! Run with cargo bench --bench operand_cost -- 4096 0
#![forbid(unsafe_code)]
mod fixture;
mod kernels;

use fixture::Body;
use kernels::{Bundle, GENERATED, HAND_ITER, HAND_ITER_COPY, WALKS};
use std::{hint::black_box, time::Instant};

#[inline(never)]
fn measure<T>(mut f: impl FnMut() -> T, count: usize) -> u128 {
    let start = Instant::now();
    for _ in 0..count {
        black_box(f());
    }
    start.elapsed().as_nanos()
}

// Calibrate until both sides take at least 500 µs per sample. The cap only
// guards against a kernel the optimizer reduced to nothing.
fn pair<T>(name: &str, batch: usize, subject: impl Fn() -> T, control: impl Fn() -> T) {
    let mut count = 1;
    while measure(&subject, count).min(measure(&control, count)) < 500_000 && count < 1 << 30 {
        count *= 2;
    }
    for sample in 0..7 {
        let (s, c) = if (sample + batch).is_multiple_of(2) {
            (measure(&subject, count), measure(&control, count))
        } else {
            let c = measure(&control, count);
            (measure(&subject, count), c)
        };
        println!("{name},{batch},{sample},{count},{s},{c}");
    }
}

/// Fails if an A/A pair's two kernels are one function. Identical code is
/// merged into one symbol, and the pair would then time one address twice
/// and miss the code-layout noise it exists to measure.
fn check_aa_distinct() {
    for (name, subject, control) in WALKS {
        if name.ends_with("_aa") {
            assert_ne!(subject as usize, control as usize, "{name}: one function");
        }
    }
    let read: fn(&[Bundle]) -> usize = Bundle::read_all::<HAND_ITER>;
    let copy: fn(&[Bundle]) -> usize = Bundle::read_all::<HAND_ITER_COPY>;
    assert_ne!(read as usize, copy as usize, "container_aa: one function");
}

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
        // `auto` runs the generated kernels and `hand` their handwritten
        // controls, skipping the callback and A/A rows that time two
        // handwritten kernels, so both modes do the same work.
        let case = &args[3];
        let body = match mode.as_str() {
            "base" => std::process::exit(0),
            "auto" => Body::build::<true>(case, n),
            "hand" => Body::build::<false>(case, n),
            _ => panic!("unknown snapshot mode"),
        };
        for _ in 0..args[4].parse::<usize>().unwrap() {
            for (name, subject, control) in WALKS {
                if name.ends_with("_callback") || name.ends_with("_aa") {
                    continue;
                }
                let kernel = if mode == "hand" { control } else { subject };
                black_box(kernel(black_box(&body)));
            }
        }
        black_box(&body);
        std::process::exit(0);
    }
    check_aa_distinct();
    println!("case,kernel,batch,sample,repeats,subject_ns,control_ns");
    let cases = ["chain", "mixed", "cfg", "dag"];
    for i in 0..cases.len() {
        let case = cases[(batch + i) % cases.len()];
        let body = Body::build::<true>(case, n);
        body.check(&Body::build::<false>(case, n), n);
        for j in 0..WALKS.len() {
            let (name, subject, control) = WALKS[(batch + j) % WALKS.len()];
            assert_eq!(subject(&body), control(&body), "{case} {name}");
            pair(
                &format!("{case},{name}"),
                batch,
                || subject(black_box(&body)),
                || control(black_box(&body)),
            );
        }
    }
    pair(
        "chain,build",
        batch,
        || Body::adds::<true>(black_box(n)),
        || Body::adds::<false>(black_box(n)),
    );
    for len in [0, 1, 4, 16] {
        let bundles = Bundle::many(len);
        let read = Bundle::read_all::<GENERATED>;
        assert_eq!(read(&bundles), Bundle::read_all::<HAND_ITER>(&bundles));
        pair(
            &format!("vec{len},container"),
            batch,
            || read(black_box(&bundles)),
            || Bundle::read_all::<HAND_ITER>(black_box(&bundles)),
        );
    }
    let bundles = Bundle::many(4);
    pair(
        "vec4,container_aa",
        batch,
        || Bundle::read_all::<HAND_ITER>(black_box(&bundles)),
        || Bundle::read_all::<HAND_ITER_COPY>(black_box(&bundles)),
    );
}
