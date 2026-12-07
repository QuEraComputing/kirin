//! `InsertionPoint::BeforeTerminator` places a statement at the end of a
//! block's statement chain: before its terminator, or where the terminator
//! will go. It lets a new block be filled in order and closed last, with the
//! terminator reading the statements before it.

mod common;

use common::{BuilderDialect, TestType, cannot_insert, new_stage};
use kirin_ir::*;

/// `owner = own_blocks { } { }; ret` in `outer`, whose argument `x` new
/// statements read.
struct Fixture {
    stage: StageInfo<BuilderDialect>,
    outer: Block,
    owner: Statement,
    ret: Statement,
    x: SSAValue,
}

fn fixture() -> Fixture {
    let mut stage = new_stage();
    let then_block = stage.block().new();
    let else_block = stage.block().new();
    let owner = stage
        .statement()
        .definition(BuilderDialect::OwnBlocks(then_block, else_block))
        .new();
    let ret = stage.statement().definition(BuilderDialect::Return).new();
    let outer = stage
        .block()
        .argument(TestType::I32)
        .stmt(owner)
        .terminator(ret)
        .new();
    let stage = stage.finalize().unwrap();
    let x = outer.expect_info(&stage).arguments()[0].into();
    Fixture {
        stage,
        outer,
        owner,
        ret,
        x,
    }
}

/// A new block filled in order, `c = compute(arg); use(c); yield c`, then
/// adopted by a new statement.
#[test]
fn fills_a_new_block_in_order() {
    let mut f = fixture();
    let (block, compute, used, term, other, other_ret, holder, events) = {
        let mut rewriter = Rewriter::new(&mut f.stage);
        let block = rewriter.new_block([TestType::I32]);
        let arg: SSAValue = block.expect_info(rewriter.stage()).arguments()[0].into();
        let result = rewriter.new_result(TestType::I32);
        let compute = rewriter
            .create(
                InsertionPoint::BeforeTerminator(block),
                BuilderDialect::Compute(arg, result),
            )
            .unwrap();
        let used = rewriter
            .create(
                InsertionPoint::BeforeTerminator(block),
                BuilderDialect::Use(result.into()),
            )
            .unwrap();
        let term = rewriter
            .create(
                InsertionPoint::Terminator(block),
                BuilderDialect::Yield(result.into()),
            )
            .unwrap();
        let other = rewriter.new_block([]);
        let other_ret = rewriter
            .create(InsertionPoint::Terminator(other), BuilderDialect::Return)
            .unwrap();
        let holder = rewriter
            .create(
                InsertionPoint::After(f.owner),
                BuilderDialect::OwnBlocks(block, other),
            )
            .unwrap();
        let events = rewriter.events().to_vec();
        (block, compute, used, term, other, other_ret, holder, events)
    };

    assert_eq!(
        events,
        [
            MutationEvent::CreatedStatement { stmt: compute },
            MutationEvent::CreatedStatement { stmt: used },
            MutationEvent::CreatedStatement { stmt: term },
            MutationEvent::ChangedTerminator { block },
            MutationEvent::CreatedStatement { stmt: other_ret },
            MutationEvent::ChangedTerminator { block: other },
            MutationEvent::CreatedStatement { stmt: holder },
        ]
    );
    assert_eq!(
        block.statements(&f.stage).collect::<Vec<_>>(),
        [compute, used]
    );
    assert_eq!(block.terminator(&f.stage), Some(term));
    assert_eq!(
        block.expect_info(&f.stage).parent(),
        Some(BlockParent::Statement(holder))
    );
    assert_eq!(verify_derived(&f.stage), Ok(()));
}

/// On a block with statements and a terminator, the statement goes after
/// the last statement, just before the terminator.
#[test]
fn appends_before_an_existing_terminator() {
    let mut f = fixture();
    let used = {
        let mut rewriter = Rewriter::new(&mut f.stage);
        rewriter
            .create(
                InsertionPoint::BeforeTerminator(f.outer),
                BuilderDialect::Use(f.x),
            )
            .unwrap()
    };

    assert_eq!(
        f.outer.statements(&f.stage).collect::<Vec<_>>(),
        [f.owner, used]
    );
    assert_eq!(f.outer.terminator(&f.stage), Some(f.ret));
    assert_eq!(verify_derived(&f.stage), Ok(()));
}

/// On a block holding only a terminator, the statement becomes its only
/// chained statement.
#[test]
fn fills_a_block_holding_only_its_terminator() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let block = rewriter.new_block([]);
    let term = rewriter
        .create(InsertionPoint::Terminator(block), BuilderDialect::Return)
        .unwrap();
    let used = rewriter
        .create(
            InsertionPoint::BeforeTerminator(block),
            BuilderDialect::Use(f.x),
        )
        .unwrap();

    assert_eq!(
        block.statements(rewriter.stage()).collect::<Vec<_>>(),
        [used]
    );
    assert_eq!(block.terminator(rewriter.stage()), Some(term));
}

/// A detached statement, here a copy, can be placed there too.
#[test]
fn inserts_a_detached_statement() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let block = rewriter.new_block([]);
    let original = rewriter
        .create(
            InsertionPoint::BeforeTerminator(block),
            BuilderDialect::Use(f.x),
        )
        .unwrap();
    let copy = rewriter
        .clone_statement(original, &mut IRMap::default())
        .unwrap();
    rewriter
        .insert(InsertionPoint::BeforeTerminator(block), copy)
        .unwrap();

    assert_eq!(
        block.statements(rewriter.stage()).collect::<Vec<_>>(),
        [original, copy]
    );
}

/// What `Before`/`After` reject, and a dead block, each without an edit.
#[test]
fn rejects_what_a_chain_cannot_hold() {
    let mut f = fixture();
    let mut rewriter = Rewriter::new(&mut f.stage);
    let block = rewriter.new_block([]);
    let at = InsertionPoint::BeforeTerminator(block);

    assert_eq!(
        rewriter.create(at, BuilderDialect::Return),
        Err(cannot_insert(at, RewriteError::UnexpectedTerminator)),
        "a terminator goes in with `InsertionPoint::Terminator`"
    );
    let target = rewriter.new_block([]);
    assert_eq!(
        rewriter.create(at, BuilderDialect::Fork(Successor::from_block(target))),
        Err(cannot_insert(at, RewriteError::NonTerminatorWithSuccessors))
    );
    let other = rewriter.new_block([]);
    assert_eq!(
        rewriter.create(at, BuilderDialect::OwnBlocks(block, other)),
        Err(cannot_insert(
            at,
            RewriteError::BodyEnclosesOwner(Body::Block(block))
        )),
        "a statement cannot go into a body it owns"
    );
    rewriter.erase_body(target).unwrap();
    let dead = InsertionPoint::BeforeTerminator(target);
    assert_eq!(
        rewriter.create(dead, BuilderDialect::Use(f.x)),
        Err(cannot_insert(dead, RewriteError::UnknownBlock(target)))
    );
    assert_eq!(block.statements(rewriter.stage()).count(), 0);
    assert_eq!(rewriter.events(), []);
}
