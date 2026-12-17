//! Run `cargo bench -p kirin-ir --bench use_index` with and without
//! `--features indexed-uses`. Times are nanoseconds per replace_operand.

#[path = "../tests/common.rs"]
mod common;

use std::{hint::black_box, time::Instant};

use common::{BuilderDialect, TestType, new_stage};
use kirin_ir::{GetInfo, Rewriter, SSAInfo, SSAValue, StageInfo, Statement, Use, verify_derived};

struct Group {
    x: SSAValue,
    y: SSAValue,
    readers: Vec<Statement>,
}

const SITES: usize = 16384;

fn fixture(fanout: usize) -> (StageInfo<BuilderDialect>, Vec<Group>) {
    let mut b = new_stage();
    let mut groups = Vec::new();
    for _ in 0..SITES / fanout {
        let x = b.block_argument().index(0);
        let mut readers: Vec<_> = (0..fanout)
            .map(|_| b.statement().definition(BuilderDialect::Use(x)).new())
            .collect();
        let block = readers
            .iter()
            .fold(
                b.block().argument(TestType::I32).argument(TestType::I32),
                |block, &stmt| block.stmt(stmt),
            )
            .new();
        let args = b.block_arena()[block].arguments();
        // Fixed permutation, identical for both storage strategies.
        let mut seed = 42u64;
        for i in (1..fanout).rev() {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            readers.swap(i, (seed >> 32) as usize % (i + 1));
        }
        groups.push(Group {
            x: args[0].into(),
            y: args[1].into(),
            readers,
        });
    }
    (b.finalize().unwrap(), groups)
}

// Begin with fresh, unedited use lists in both scenarios. Include Rewriter
// construction, event logging, index setup, maintenance and Rewriter drop.
fn measure(mut stage: StageInfo<BuilderDialect>, groups: &[Group], count: usize) -> f64 {
    let start = Instant::now();
    {
        let mut rw = Rewriter::new(&mut stage);
        for group in groups {
            for &reader in &group.readers[..count] {
                black_box(rw.replace_operand(reader, 0, group.y).unwrap());
            }
        }
        black_box(rw.events());
    }
    let ns = start.elapsed().as_nanos() as f64;
    for group in groups {
        assert_eq!(
            group.x.expect_info(&stage).uses().len(),
            group.readers.len() - count
        );
        assert_eq!(group.y.expect_info(&stage).uses().len(), count);
    }
    verify_derived(&stage).unwrap();
    ns / (groups.len() * count) as f64
}

fn main() {
    eprintln!(
        "Use={} B SSAInfo={} B",
        size_of::<Use>(),
        size_of::<SSAInfo<BuilderDialect>>()
    );
    println!("fanout,one_per_value_ns,all_ns");
    for fanout in [1, 2, 8, 32, 64, 128, 256, 512, 1024, 4096] {
        let (stage, groups) = fixture(fanout);
        let single = measure(stage.clone(), &groups, 1);
        let all = measure(stage, &groups, fanout);
        println!("{fanout},{single:.2},{all:.2}");
    }
}
