//! Measure a chain of one-input, one-result operations in the real stage arenas.
//!
//! cargo run --release -p kirin-ir --example arena_ids -- 100000 10
//! Arguments are chain length and samples (after one warm-up). For a process
//! peak, run the built executable directly under /usr/bin/time -v.

#[path = "../tests/common.rs"]
mod common;

use common::{BuilderDialect, TestType, make_compute, new_stage};
use kirin_ir::*;
use std::hint::black_box;
use std::time::Instant;

type Stage = StageInfo<BuilderDialect>;
type StmtSlot = Item<StatementInfo<BuilderDialect>>;
type ValueSlot = Item<Option<SSAInfo<BuilderDialect>>>;

fn chain(count: usize) -> (Stage, Block) {
    let mut stage = new_stage();
    let mut value = stage.block_argument().index(0);
    let mut statements = Vec::with_capacity(count);
    for _ in 0..count {
        let (statement, result) = make_compute(&mut stage, value);
        statements.push(statement);
        value = result;
    }
    let term = stage
        .statement()
        .definition(BuilderDialect::Yield(value))
        .new();
    let mut block = stage.block().argument(TestType::I32);
    for statement in statements {
        block = block.stmt(statement);
    }
    let block = block.terminator(term).new();
    (stage.finalize().unwrap(), block)
}

fn walk(stage: &Stage, block: Block) -> usize {
    block
        .statements(stage)
        .map(|statement| {
            let BuilderDialect::Compute(_, result) = statement.definition(stage) else {
                unreachable!()
            };
            result.expect_info(stage).uses().len()
        })
        .sum()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let count = args
        .next()
        .unwrap_or_else(|| "100000".into())
        .parse()
        .unwrap();
    let samples: usize = args.next().unwrap_or_else(|| "10".into()).parse().unwrap();
    assert!(count > 0);
    eprintln!(
        "bytes: Id={} Statement={} Option<Statement>={} LinkedListNode<Statement>={} Body={} Use={} StmtSlot={} ValueSlot={}",
        size_of::<Id>(),
        size_of::<Statement>(),
        size_of::<Option<Statement>>(),
        size_of::<LinkedListNode<Statement>>(),
        size_of::<Body>(),
        size_of::<Use>(),
        size_of::<StmtSlot>(),
        size_of::<ValueSlot>()
    );
    println!("count,build_ns,walk_ns,verify_ns,drop_ns,total_ns");
    for sample in 0..=samples {
        let start = Instant::now();
        let (stage, block) = chain(count);
        let built = Instant::now();
        let uses = walk(black_box(&stage), block);
        let walked = Instant::now();
        verify_derived(&stage).unwrap();
        let verified = Instant::now();
        if sample == 0 {
            // Include the placeholder tombstone. Exclude spare capacity and
            // all allocations outside the two largest arenas.
            let slots = stage.statement_arena().len() * size_of::<StmtSlot>()
                + stage.ssa_arena().len() * size_of::<ValueSlot>();
            eprintln!("statement and SSA slot bytes: {slots}");
        }
        drop(stage);
        let end = Instant::now();
        assert_eq!(uses, count);
        if sample != 0 {
            println!(
                "{count},{},{},{},{},{}",
                (built - start).as_nanos(),
                (walked - built).as_nanos(),
                (verified - walked).as_nanos(),
                (end - verified).as_nanos(),
                (end - start).as_nanos()
            );
        }
    }
}
