//! Measure the shared driver with synthetic push/return chains.
//! Run with `cargo run --release -p kirin-interpreter --example frame_stack`.
//! Each row reports the median over nine batches after warmup. Fresh runs include
//! allocation and drop. Reused stacks keep capacity between runs. Depth excludes
//! the root. This isolates stack operations from dialect and IR traversal costs.

use std::{hint::black_box, time::Instant};

use kirin_interpreter::{Frame, FrameEffect, FrameEngine, InterpreterError, drive_frames};
use smallvec::SmallVec;

struct Engine;

impl FrameEngine for Engine {
    type Error = InterpreterError;
}

struct Call {
    depth: usize,
    seed: usize,
}

impl Frame<Engine> for Call {
    type Completion = usize;

    fn step_into(self, _: &mut Engine) -> Result<FrameEffect<Self, usize>, InterpreterError> {
        if self.depth == 0 {
            return Ok(FrameEffect::Complete(self.seed));
        }
        let child = Self {
            depth: self.depth - 1,
            seed: self.seed,
        };
        Ok(FrameEffect::Push {
            parent: self,
            child,
        })
    }

    fn resume_into(
        self,
        value: usize,
        _: &mut Engine,
    ) -> Result<FrameEffect<Self, usize>, InterpreterError> {
        Ok(FrameEffect::Complete(value + self.depth))
    }

    fn resume_done_into(
        self,
        _: &mut Engine,
    ) -> Result<FrameEffect<Self, usize>, InterpreterError> {
        unreachable!("each child returns a value")
    }
}

fn measure(depth: usize, case: &str, mut run: impl FnMut(Call) -> usize) {
    let iterations = 200_000 / (depth + 1);
    let expected = depth * (depth + 1) / 2;
    let mut batch = || {
        let start = Instant::now();
        for seed in 0..iterations {
            let result = run(black_box(Call { depth, seed }));
            assert_eq!(result, seed + expected);
        }
        start.elapsed()
    };
    batch();
    let mut times = [(); 9].map(|()| batch());
    times.sort_unstable();
    let ns = times[4].as_secs_f64() * 1e9 / iterations as f64;
    println!("{depth},{case},{ns:.2}");
}

fn main() {
    println!("depth,case,ns_per_run");
    for depth in [1, 7, 8, 64, 1024] {
        measure(depth, "vec_fresh", |root| {
            let mut stack = Vec::new();
            stack.push(root);
            drive_frames(&mut Engine, &mut stack).unwrap()
        });
        let mut stack = Vec::new();
        measure(depth, "vec_reused", |root| {
            stack.push(root);
            drive_frames(&mut Engine, &mut stack).unwrap()
        });
        assert!(stack.is_empty());

        type Inline = SmallVec<[Call; 8]>;
        measure(depth, "inline_fresh", |root| {
            let mut stack = Inline::new();
            stack.push(root);
            drive_frames(&mut Engine, &mut stack).unwrap()
        });
        let mut stack = Inline::new();
        measure(depth, "inline_reused", |root| {
            stack.push(root);
            drive_frames(&mut Engine, &mut stack).unwrap()
        });
        assert!(stack.is_empty());
        assert_eq!(stack.spilled(), depth >= 8);
    }
}
