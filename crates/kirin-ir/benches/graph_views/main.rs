//! Interleaved matched passes, emitting raw CSV timings in nanoseconds.

#[path = "../../tests/common.rs"]
mod common;

mod fixture;

use common::new_stage;
use fixture::Fixture;
use kirin_ir::{SSAValue, Statement, verify_derived};
use std::time::Instant;

type Edge = (Statement, Statement, SSAValue);

#[derive(Clone, Copy, Debug)]
enum Mode {
    Stored,
    Borrowed,
    StoredView,
    OmittedView,
    Temporary,
}

fn run(chain: bool, n: usize, mode: Mode) -> [u128; 7] {
    let retain = matches!(mode, Mode::Stored | Mode::Borrowed | Mode::StoredView);
    let start = Instant::now();
    let mut b = new_stage();
    let fixture = if chain { Fixture::chain } else { Fixture::ring }(&mut b, n, retain);
    let built = Instant::now();
    let mut stage = b.finalize().unwrap();
    let finalized = Instant::now();
    fixture.edit(&mut stage);
    let edited = Instant::now();
    verify_derived(&stage).unwrap();
    let verified = Instant::now();
    let mut output = Vec::with_capacity(n);
    fixture.scan(&stage, mode, &mut output);
    let scanned = Instant::now();

    fixture.check(n, &mut output);
    let start_drop = Instant::now();
    drop((fixture, stage, output));
    let cleanup = start_drop.elapsed();
    [
        built - start,
        finalized - built,
        edited - finalized,
        verified - edited,
        scanned - verified,
        cleanup,
        (scanned - start) + cleanup,
    ]
    .map(|t| t.as_nanos())
}

fn main() {
    println!("shape,n,trial,mode,build,finalize,edit,verify,scan,drop,total");
    let modes = [
        Mode::Stored,
        Mode::Borrowed,
        Mode::StoredView,
        Mode::OmittedView,
        Mode::Temporary,
    ];
    for chain in [true, false] {
        let shape = if chain { "chain" } else { "ring" };
        for n in [256, 4096, 16384] {
            // A balanced Latin square and its reverse rotate both run
            // position and preceding mode, reducing allocator carry-over.
            for trial in -10_i32..30 {
                let row = trial.rem_euclid(10) as usize;
                let mut order = [0, 1, 4, 2, 3];
                if row >= 5 {
                    order.reverse();
                }
                for index in order {
                    let mode = modes[(row + index) % modes.len()];
                    let [build, finalize, edit, verify, scan, drop, total] = run(chain, n, mode);
                    if trial >= 0 {
                        println!(
                            "{shape},{n},{trial},{mode:?},{build},{finalize},{edit},{verify},{scan},{drop},{total}"
                        );
                    }
                }
            }
        }
    }
}
