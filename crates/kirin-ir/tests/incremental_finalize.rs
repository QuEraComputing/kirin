//! `StageInfo::with_builder` derives metadata only for what a session added,
//! unless the session changed something that already existed. Either way the
//! stage must come back exactly as a full derivation of the same IR would
//! leave it, including the order of every use and predecessor list.

mod common;

use common::*;
use kirin_ir::*;

/// A small deterministic generator, so a failure reproduces.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// Every live item of every arena, printed. Equal dumps mean equal IR and
/// equal metadata, in order.
fn dump(stage: &StageInfo<BuilderDialect>) -> Vec<String> {
    let mut out = Vec::new();
    out.extend(stage.ssa_arena().iter().map(|i| format!("{:?}", **i)));
    out.extend(stage.statement_arena().iter().map(|i| format!("{:?}", **i)));
    out.extend(stage.block_arena().iter().map(|i| format!("{:?}", **i)));
    out.extend(stage.cfg_arena().iter().map(|i| format!("{:?}", **i)));
    out.extend(stage.digraph_arena().iter().map(|i| format!("{:?}", **i)));
    out.extend(stage.ungraph_arena().iter().map(|i| format!("{:?}", **i)));
    out
}

fn assert_matches_full_derivation(stage: &StageInfo<BuilderDialect>, session: usize) {
    verify_derived(stage).unwrap_or_else(|e| panic!("session {session}: {e}"));
    let full = BuilderStageInfo::from(stage.clone())
        .finalize()
        .unwrap_or_else(|e| panic!("session {session}: {e}"));
    assert_eq!(dump(stage), dump(&full), "session {session}");
}

/// The values and blocks built so far, which later sessions refer to.
#[derive(Default)]
struct Built {
    values: Vec<SSAValue>,
    blocks: Vec<Block>,
    /// Blocks built empty, which a later session may fill.
    empty: Vec<Block>,
}

/// One session: new blocks whose statements read older values and branch to
/// older blocks, sometimes grouped in a new CFG, sometimes a new digraph
/// yielding an older value. Sometimes it also changes something older, which
/// makes finalization derive the whole stage again.
fn session(stage: &mut BuilderStageInfo<BuilderDialect>, built: &mut Built, rng: &mut Lcg) {
    let mut new_blocks = Vec::new();
    for _ in 0..1 + rng.below(3) {
        let arity = 1 + rng.below(2);
        // Statements read values earlier sessions built.
        let readable = built.values.clone();
        let mut stmts = Vec::new();
        for _ in 0..if readable.is_empty() { 0 } else { rng.below(4) } {
            let definition = match rng.below(2) {
                0 => BuilderDialect::Use(rng.pick(&readable)),
                _ => BuilderDialect::Add(rng.pick(&readable), rng.pick(&readable)),
            };
            stmts.push(stage.statement().definition(definition).new());
        }
        let mut targets = built.blocks.clone();
        targets.extend(&new_blocks);
        let terminator = match (rng.below(4), targets.is_empty() || readable.is_empty()) {
            (_, true) | (0, _) => BuilderDialect::Return,
            (1, _) => BuilderDialect::Branch(Successor::from_block(rng.pick(&targets))),
            (2, _) => BuilderDialect::CondBranch(
                Successor::from_block(rng.pick(&targets)),
                Successor::from_block(rng.pick(&targets)),
            ),
            _ => BuilderDialect::Jump(
                Successor::from_block(rng.pick(&targets)),
                vec![rng.pick(&readable)],
            ),
        };
        let terminator = stage.statement().definition(terminator).new();
        let mut block = stage.block();
        for _ in 0..arity {
            block = block.argument(TestType::I32);
        }
        for stmt in stmts {
            block = block.stmt(stmt);
        }
        let block = block.terminator(terminator).new();
        let arguments = stage.block_arena()[block].arguments();
        built
            .values
            .extend(arguments.iter().map(|&a| SSAValue::from(a)));
        new_blocks.push(block);
    }
    if rng.below(2) == 0 {
        let mut cfg = stage.cfg();
        for &block in &new_blocks {
            cfg = cfg.add_block(block);
        }
        cfg.new();
    }
    if rng.below(3) == 0 && !built.values.is_empty() {
        let read = rng.pick(&built.values);
        let node = stage
            .statement()
            .definition(BuilderDialect::Use(read))
            .new();
        stage
            .digraph()
            .node(node)
            .yield_value(rng.pick(&built.values))
            .new();
    }
    if rng.below(4) == 0 {
        built.empty.push(stage.block().new());
    }
    built.blocks.extend(new_blocks);

    match rng.below(6) {
        // Fill a block an earlier session left empty.
        0 if !built.empty.is_empty() => {
            let block = built.empty.swap_remove(rng.below(built.empty.len()));
            let read = rng.pick(&built.values);
            let stmt = stage
                .statement()
                .definition(BuilderDialect::Use(read))
                .new();
            stage.attach_statements_to_block(block, &[stmt], None);
        }
        // Retype an older value.
        1 => {
            let value = rng.pick(&built.values);
            stage
                .ssa_mut(value)
                .expect("live value")
                .set_ty(TestType::I64);
        }
        _ => {}
    }
}

#[test]
fn with_builder_matches_a_full_derivation() {
    for seed in 0..40 {
        let mut rng = Lcg(seed);
        let mut stage = new_stage().finalize().expect("empty stage");
        let mut built = Built::default();
        for n in 0..25 {
            stage
                .with_builder(|b| session(b, &mut built, &mut rng))
                .expect("the session builds valid IR");
            assert_matches_full_derivation(&stage, n);
        }
    }
}

/// A session that only adds IR leaves the older metadata as it was and adds
/// the new uses and predecessors in the order a full derivation gives.
#[test]
fn adding_a_reader_keeps_older_uses_in_order() {
    let mut stage = new_stage();
    let x = stage.block_argument().index(0);
    let reader = stage.statement().definition(BuilderDialect::Use(x)).new();
    let ret = stage.statement().definition(BuilderDialect::Return).new();
    let entry = stage
        .block()
        .argument(TestType::I32)
        .stmt(reader)
        .terminator(ret)
        .new();
    let mut stage = stage.finalize().expect("valid IR");
    let x = SSAValue::from(entry.expect_info(&stage).arguments()[0]);

    stage
        .with_builder(|b| {
            let node = b.statement().definition(BuilderDialect::Use(x)).new();
            b.digraph().node(node).yield_value(x).new();
            let branch = b
                .statement()
                .definition(BuilderDialect::Branch(Successor::from_block(entry)))
                .new();
            b.block().terminator(branch).new();
        })
        .expect("the session builds valid IR");
    assert_matches_full_derivation(&stage, 0);
    // The new statement use goes before the new yield, after the older use.
    let uses = x.expect_info(&stage).uses();
    assert!(matches!(
        uses.as_slice(),
        [
            Use::StatementOperand { stmt: first, .. },
            Use::StatementOperand { .. },
            Use::DiGraphYield { .. },
        ] if *first == reader
    ));
    assert_eq!(entry.expect_info(&stage).predecessors().len(), 1);
}

/// One session adding many readers of an older value, some older readers
/// and an older yield, keeps the order a full derivation gives.
#[test]
fn many_new_readers_of_an_older_value_keep_full_derivation_order() {
    let mut stage = new_stage();
    let x = stage.block_argument().index(0);
    let reader = stage.statement().definition(BuilderDialect::Use(x)).new();
    let ret = stage.statement().definition(BuilderDialect::Return).new();
    let entry = stage
        .block()
        .argument(TestType::I32)
        .stmt(reader)
        .terminator(ret)
        .new();
    let mut stage = stage.finalize().expect("valid IR");
    let x = SSAValue::from(entry.expect_info(&stage).arguments()[0]);
    stage
        .with_builder(|b| {
            let node = b.statement().definition(BuilderDialect::Use(x)).new();
            b.digraph().node(node).yield_value(x).new();
        })
        .expect("the session builds valid IR");
    let older = x.expect_info(&stage).uses().len();

    stage
        .with_builder(|b| {
            let readers: Vec<_> = (0..8)
                .map(|_| b.statement().definition(BuilderDialect::Use(x)).new())
                .collect();
            let node = b.statement().definition(BuilderDialect::Use(x)).new();
            b.digraph().node(node).yield_value(x).new();
            let ret = b.statement().definition(BuilderDialect::Return).new();
            readers
                .into_iter()
                .fold(b.block(), |block, stmt| block.stmt(stmt))
                .terminator(ret)
                .new();
        })
        .expect("the session builds valid IR");
    assert_matches_full_derivation(&stage, 0);
    assert_eq!(x.expect_info(&stage).uses().len(), older + 10);
}

/// Installing a session's uses of an older value is linear in them: each
/// value's list is spliced once, not shifted once per new use.
#[test]
fn many_new_readers_of_an_older_value_install_in_linear_time() {
    const READERS: usize = 200_000;
    let mut stage = new_stage();
    let x = stage.block_argument().index(0);
    let reader = stage.statement().definition(BuilderDialect::Use(x)).new();
    let ret = stage.statement().definition(BuilderDialect::Return).new();
    let entry = stage
        .block()
        .argument(TestType::I32)
        .stmt(reader)
        .terminator(ret)
        .new();
    let mut stage = stage.finalize().expect("valid IR");
    let x = SSAValue::from(entry.expect_info(&stage).arguments()[0]);

    let start = std::time::Instant::now();
    stage
        .with_builder(|b| {
            let readers: Vec<_> = (0..READERS)
                .map(|_| b.statement().definition(BuilderDialect::Use(x)).new())
                .collect();
            let ret = b.statement().definition(BuilderDialect::Return).new();
            readers
                .into_iter()
                .fold(b.block(), |block, stmt| block.stmt(stmt))
                .terminator(ret)
                .new();
        })
        .expect("the session builds valid IR");
    let elapsed = start.elapsed();
    assert_eq!(x.expect_info(&stage).uses().len(), READERS + 1);
    // Linear work takes well under a second even unoptimized; inserting one
    // use at a time scans the growing list, ~2·10^10 steps, taking minutes.
    assert!(
        elapsed < std::time::Duration::from_secs(20),
        "installing {READERS} uses took {elapsed:?}"
    );
}

/// A session reading an older value costs what it adds, not the length of
/// that value's existing use list: the splice point for its new statement
/// uses is found from the end of the list, where the yields sit.
#[test]
fn reading_a_widely_used_older_value_costs_what_the_session_adds() {
    const OLDER_USES: usize = 200_000;
    const SESSIONS: usize = 20_000;
    let mut stage = new_stage();
    let x = stage.block_argument().index(0);
    let reader = stage.statement().definition(BuilderDialect::Use(x)).new();
    let ret = stage.statement().definition(BuilderDialect::Return).new();
    let entry = stage
        .block()
        .argument(TestType::I32)
        .stmt(reader)
        .terminator(ret)
        .new();
    let mut stage = stage.finalize().expect("valid IR");
    let x = SSAValue::from(entry.expect_info(&stage).arguments()[0]);
    stage
        .with_builder(|b| {
            let readers: Vec<_> = (1..OLDER_USES)
                .map(|_| b.statement().definition(BuilderDialect::Use(x)).new())
                .collect();
            let node = b.statement().definition(BuilderDialect::Use(x)).new();
            b.digraph().node(node).yield_value(x).new();
            let ret = b.statement().definition(BuilderDialect::Return).new();
            readers
                .into_iter()
                .fold(b.block(), |block, stmt| block.stmt(stmt))
                .terminator(ret)
                .new();
        })
        .expect("the session builds valid IR");

    let start = std::time::Instant::now();
    for _ in 0..SESSIONS {
        stage
            .with_builder(|b| {
                let reader = b.statement().definition(BuilderDialect::Use(x)).new();
                let ret = b.statement().definition(BuilderDialect::Return).new();
                b.block().stmt(reader).terminator(ret).new();
            })
            .expect("the session builds valid IR");
    }
    let elapsed = start.elapsed();
    let uses = x.expect_info(&stage).uses();
    assert_eq!(uses.len(), OLDER_USES + 2 + SESSIONS);
    assert!(matches!(uses.last(), Some(Use::DiGraphYield { .. })));
    assert_matches_full_derivation(&stage, SESSIONS);
    // Each session does a few microseconds of work; scanning the older
    // list from the front costs 4·10^9 steps over all sessions.
    assert!(
        elapsed < std::time::Duration::from_secs(5),
        "{SESSIONS} one-reader sessions took {elapsed:?}"
    );
}

/// An older statement may name a value id that does not exist yet. The
/// session that built it derived a finding for that operand, so its mirrors
/// do not cover it; the session that later allocates the id must still record
/// the older use.
#[test]
fn an_older_operand_naming_a_later_value_is_recorded_when_it_appears() {
    let mut stage = BuilderStageInfo::<BuilderDialect>::default()
        .finalize()
        .unwrap();
    stage
        .with_builder(|b| {
            let future = b.next_ssa_id();
            let reader = b.statement().definition(BuilderDialect::Use(future)).new();
            let ret = b.statement().definition(BuilderDialect::Return).new();
            let block = b.block().new();
            b.attach_statements_to_block(block, &[reader], Some(ret));
        })
        .expect("the dangling operand is not an SSA the session created");
    stage
        .with_builder(|b| {
            let ret = b.statement().definition(BuilderDialect::Return).new();
            b.block().argument(TestType::I32).terminator(ret).new();
        })
        .expect("the session builds valid IR");
    assert_matches_full_derivation(&stage, 2);
}

/// An older terminator may target a block id that does not exist yet; the
/// session that allocates it must still record the older predecessor.
#[test]
fn an_older_successor_naming_a_later_block_is_recorded_when_it_appears() {
    let mut stage = BuilderStageInfo::<BuilderDialect>::default()
        .finalize()
        .unwrap();
    stage
        .with_builder(|b| {
            let block = b.block().new();
            let future = b.block_arena().next_id();
            let jump = b
                .statement()
                .definition(BuilderDialect::Branch(Successor::from_block(future)))
                .new();
            b.attach_statements_to_block(block, &[], Some(jump));
        })
        .expect("the dangling successor is not an SSA the session created");
    stage
        .with_builder(|b| {
            let ret = b.statement().definition(BuilderDialect::Return).new();
            b.block().terminator(ret).new();
        })
        .expect("the session builds valid IR");
    assert_matches_full_derivation(&stage, 2);
}
