//! Run with `cargo test --release -p kirin-ir --test rewrite_tracking_bench -- --ignored --nocapture`.
//! The timed region includes rewriter creation, the edits, and drop. A full
//! derived-metadata check and the input construction stay outside the timer.

mod common;

use common::{BuilderDialect, make_split, new_stage};
use kirin_ir::*;
use std::hint::black_box;
use std::time::Instant;

const SLOTS: usize = 131_072;

struct Edits {
    readers: Vec<Statement>,
    x: SSAValue,
    y: SSAValue,
}

impl Edits {
    fn new(fanout: usize) -> (StageInfo<BuilderDialect>, Self) {
        let mut builder = new_stage();
        let (split, x, y) = make_split(&mut builder);
        let readers: Vec<_> = (0..fanout)
            .map(|_| builder.statement().definition(BuilderDialect::Use(x)).new())
            .collect();
        readers
            .iter()
            .fold(builder.block().stmt(split), |b, &s| b.stmt(s))
            .new();
        (builder.finalize().unwrap(), Self { readers, x, y })
    }

    fn run<S: MutationSink>(&self, rw: &mut Rewriter<'_, BuilderDialect, S>) {
        let (mut old, mut new) = (self.x, self.y);
        for _ in 0..SLOTS / self.readers.len() {
            if self.readers.len() == 1 {
                rw.replace_operand(self.readers[0], 0, new).unwrap();
            } else {
                rw.replace_all_uses(old, new).unwrap();
            }
            std::mem::swap(&mut old, &mut new);
        }
        black_box(rw.edited());
    }
}

#[test]
#[ignore = "manual release benchmark"]
fn tracking_cost_per_rewritten_operand() {
    for fanout in [1, 64, 4096] {
        let (mut stage, edits) = Edits::new(fanout);
        let expected = if fanout == 1 {
            SLOTS
        } else {
            SLOTS + SLOTS / fanout
        };
        let mut samples = [Vec::new(), Vec::new(), Vec::new()];
        // Rotate order across samples, discarding one initial warmup.
        for round in 0..=15 {
            for offset in 0..3 {
                let mode = (round + offset) % 3;
                let mut events = 0;
                let start = Instant::now();
                match mode {
                    0 => {
                        let mut rw = Rewriter::new(&mut stage);
                        edits.run(&mut rw);
                        events = black_box(rw.events()).len();
                    }
                    1 => edits.run(&mut Rewriter::with_sink(&mut stage, |_| events += 1)),
                    _ => edits.run(&mut Rewriter::without_events(&mut stage)),
                }
                let elapsed = start.elapsed();
                assert_eq!(events, if mode == 2 { 0 } else { expected });
                assert!(
                    edits
                        .readers
                        .iter()
                        .all(|s| s.definition(&stage) == &BuilderDialect::Use(edits.x))
                );
                verify_derived(&stage).unwrap();
                if round > 0 {
                    samples[mode].push(elapsed.as_secs_f64() * 1e9 / SLOTS as f64);
                }
            }
        }
        println!(
            "{fanout} reader(s), {SLOTS} rewritten slots, {} bytes of log entries",
            expected * size_of::<MutationEvent>()
        );
        for (name, mut times) in ["log", "listener", "edit flag"].into_iter().zip(samples) {
            times.sort_by(f64::total_cmp);
            println!(
                "  {name}: {:.2} ns/slot (quartiles {:.2}–{:.2})",
                times[7], times[3], times[11]
            );
        }
    }
}
