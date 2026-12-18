//! Which slots an unchecked finalization derives, so a `with_builder` call
//! costs what it builds rather than the size of the stage.

use super::Since;
use crate::testing::dialect::{TestLang, TestType, new_stage};
use crate::{Block, Builder, BuilderStageInfo, SSAValue, StageInfo};

/// A finalized stage of `n` blocks, each reading its own argument.
fn stage_of(n: usize) -> (StageInfo<TestLang>, Vec<Block>) {
    let mut stage = new_stage();
    let blocks = (0..n)
        .map(|_| {
            let x = stage.block_argument().index(0);
            let reader = stage.statement().definition(TestLang::Use(x)).new();
            let ret = stage.statement().definition(TestLang::Return).new();
            stage
                .block()
                .argument(TestType::I32)
                .stmt(reader)
                .terminator(ret)
                .new()
        })
        .collect();
    (stage.finalize().expect("valid IR"), blocks)
}

/// Where finalizing would start after `build` runs on `stage`.
fn since_after(
    stage: StageInfo<TestLang>,
    build: impl FnOnce(&mut Builder<'_, TestLang>),
) -> Since {
    let mut builder = BuilderStageInfo::from(stage);
    build(&mut builder.builder());
    Since::incremental(&StageInfo::from_parts(
        builder.nodes,
        builder.ssas.into_finished(),
        Default::default(),
    ))
}

fn first_value(stage: &StageInfo<TestLang>, block: Block) -> SSAValue {
    stage.nodes.blocks[block].arguments[0].into()
}

#[test]
fn adding_ir_derives_only_what_was_added() {
    let (stage, blocks) = stage_of(100);
    let x = first_value(&stage, blocks[0]);
    let (ssas, statements) = (stage.ssa_arena().len(), stage.nodes.statements.len());
    let block_count = stage.nodes.blocks.len();
    let since = since_after(stage, |b| {
        let reader = b.statement().definition(TestLang::Use(x)).new();
        b.block().stmt(reader).new();
    });
    assert_eq!(since.ssas, ssas);
    assert_eq!(since.statements, statements);
    assert_eq!(since.blocks, block_count);
}

#[test]
fn changing_an_older_item_derives_everything() {
    let (stage, blocks) = stage_of(3);
    let x = first_value(&stage, blocks[0]);
    let since = since_after(stage, |b| {
        let body = b.blocks[blocks[1]].statements;
        let reader = *body.head().expect("block has a reader");
        b.inner.nodes.statements[reader].definition = TestLang::Use(x);
    });
    assert_eq!(since.statements, 0);
    assert_eq!(since.ssas, 0);
}

#[test]
fn a_new_statement_in_an_older_block_derives_everything() {
    let (stage, blocks) = stage_of(3);
    let x = first_value(&stage, blocks[0]);
    let since = since_after(stage, |b| {
        let reader = b.statement().definition(TestLang::Use(x)).new();
        // Parent it to an older block without borrowing that block.
        b.inner.nodes.statements.items[crate::arena::Id::from(reader).raw()].parent =
            Some(crate::StatementParent::Block(blocks[2]));
    });
    assert_eq!(since.statements, 0);
}

#[test]
fn with_builder_seals_what_it_derived() {
    let (mut stage, blocks) = stage_of(3);
    let x = first_value(&stage, blocks[0]);
    stage
        .with_builder(|b| {
            let reader = b.statement().definition(TestLang::Use(x)).new();
            b.block().stmt(reader).new();
        })
        .expect("the session builds valid IR");
    let since = Since::incremental(&stage);
    assert_eq!(since.statements, stage.nodes.statements.len());
    assert_eq!(since.blocks, stage.nodes.blocks.len());
    assert_eq!(since.ssas, stage.ssa_arena().len());
}

/// A statement parented to a digraph id no session has allocated is
/// rejected, even when the stage has no digraph at all. The session is
/// undone and the stage stays sealed, so the next session derives only what
/// it adds and does not see the rejected member.
#[test]
fn a_member_of_a_future_digraph_is_rejected_and_undone() {
    let (mut stage, blocks) = stage_of(1);
    let x = first_value(&stage, blocks[0]);
    assert!(stage.nodes.digraphs.is_empty());
    let err = stage
        .with_builder(|b| {
            let future = b.digraph_arena().next_id();
            let node = b.statement().definition(TestLang::Use(x)).new();
            b.inner.nodes.statements[node].parent = Some(crate::StatementParent::DiGraph(future));
        })
        .expect_err("the node's digraph does not exist");
    assert!(
        matches!(&err, crate::FinalizeError::MalformedIR(f) if matches!(
            f.as_slice(),
            [crate::Finding::DanglingParent(_)]
        )),
        "{err}"
    );
    let since = Since::incremental(&stage);
    assert_eq!(since.statements, stage.nodes.statements.len());
    assert_eq!(since.ssas, stage.ssa_arena().len());
    stage
        .with_builder(|b| {
            let other = b.statement().definition(TestLang::Use(x)).new();
            b.digraph().node(other).new();
        })
        .expect("the session builds valid IR");
    crate::verify_derived(&stage).expect("mirrors match the IR");
    let graph = stage.nodes.digraphs.iter().next().expect("one digraph");
    assert_eq!(graph.members().count(), 1);
}

/// A failed session leaves every arena sealed as before, even one that
/// wrote older items, so the next session's derivation starts past them.
#[test]
fn a_failed_session_leaves_the_stage_sealed() {
    let (mut stage, blocks) = stage_of(3);
    let x = first_value(&stage, blocks[0]);
    stage
        .with_builder(|b| {
            let reader = b.statement().definition(TestLang::Use(x)).new();
            b.attach_statements_to_block(blocks[1], &[reader], None);
            b.block_argument().index(0);
        })
        .expect_err("the placeholder is never resolved");
    let since = Since::incremental(&stage);
    assert_eq!(since.ssas, stage.ssa_arena().len());
    assert_eq!(since.statements, stage.nodes.statements.len());
    assert_eq!(since.blocks, stage.nodes.blocks.len());
}

/// Attaching older detached statements to a new module changes no mirror,
/// so the session that does it derives only what it adds, as program text
/// does when it creates a module after emitting its members.
#[test]
fn attaching_older_statements_to_a_new_module_derives_only_what_was_added() {
    let (mut stage, blocks) = stage_of(3);
    let x = first_value(&stage, blocks[0]);
    let members = stage
        .with_builder(|b| {
            let first = b.statement().definition(TestLang::Use(x)).new();
            let second = b.statement().definition(TestLang::Use(x)).new();
            vec![first, second]
        })
        .expect("the session builds valid IR");
    let statements = stage.nodes.statements.len();
    let mut attached = stage.clone();
    let since = since_after(stage, |b| {
        b.module().members(members.clone()).new();
    });
    assert_eq!(since.statements, statements);
    attached
        .with_builder(|b| b.module().members(members).new())
        .expect("the session builds valid IR");
    crate::verify_derived(&attached).expect("mirrors match the IR");
}

/// No derived metadata reads a value's type, so retyping an older value
/// derives only what was added; changing its kind derives everything, as
/// graph topology reads it.
#[test]
fn retyping_an_older_value_derives_only_what_was_added() {
    let (stage, blocks) = stage_of(3);
    let x = first_value(&stage, blocks[0]);
    let ssas = stage.ssa_arena().len();
    let since = since_after(stage.clone(), |b| {
        b.ssa_mut(x).expect("x is live").set_ty(TestType::Any);
    });
    assert_eq!(since.ssas, ssas);

    let since = since_after(stage.clone(), |b| {
        b.ssa_mut(x)
            .expect("x is live")
            .set_kind(crate::SSAKind::BlockArgument(blocks[1], 0));
    });
    assert_eq!(since.ssas, 0);

    let mut retyped = stage;
    retyped
        .with_builder(|b| b.ssa_mut(x).expect("x is live").set_ty(TestType::Any))
        .expect("the session builds valid IR");
    let info = retyped.ssa_arena()[x].as_ref().expect("x is live");
    assert_eq!(info.ty(), &TestType::Any);
    crate::verify_derived(&retyped).expect("mirrors match the IR");
}

/// On a stage of ten thousand blocks, every session that only adds IR
/// reading older values derives only what it adds, so each costs what it
/// builds. Guards against a change that makes a session derive the stage.
#[test]
fn sessions_on_a_large_stage_stay_incremental() {
    let (mut stage, blocks) = stage_of(10_000);
    for i in 0..20 {
        let x = first_value(&stage, blocks[i * 487 % blocks.len()]);
        let y = first_value(&stage, blocks[i * 911 % blocks.len()]);
        let build = |b: &mut Builder<'_, TestLang>| {
            let add = b.statement().definition(TestLang::Add(x, y)).new();
            let ret = b.statement().definition(TestLang::Return).new();
            b.block().stmt(add).terminator(ret).new();
        };
        let sealed = (
            stage.ssa_arena().len(),
            stage.nodes.statements.len(),
            stage.nodes.blocks.len(),
        );
        let since = since_after(stage.clone(), build);
        assert_eq!((since.ssas, since.statements, since.blocks), sealed);
        stage
            .with_builder(build)
            .expect("the session builds valid IR");
    }
    crate::verify_derived(&stage).expect("mirrors match the IR");
}

/// A clone of the whole stage copies the mirrors with the arenas they
/// describe, so its sessions stay incremental.
#[test]
fn a_clone_of_the_stage_stays_incremental() {
    let (stage, _) = stage_of(3);
    let copy = stage.clone();
    assert_eq!(
        Since::incremental(&copy).statements,
        stage.nodes.statements.len()
    );
}

/// Node arenas sealed by one derivation beside an SSA arena sealed by
/// another derive everything, though each seal on its own is clean.
#[test]
fn arenas_sealed_by_different_derivations_derive_everything() {
    let (mut stage, _) = stage_of(3);
    let (other, _) = stage_of(3);
    *stage = (*other).clone();
    assert_eq!(stage.nodes.statements.unwritten_sealed(), Some(6));
    assert_eq!(
        stage.ssa_arena().unwritten_sealed(),
        Some(stage.ssa_arena().len())
    );
    assert_eq!(Since::incremental(&stage).statements, 0);
    stage
        .with_builder(|_| ())
        .expect("an empty session succeeds");
    assert_eq!(Since::incremental(&stage).statements, 6);
}

/// Ending a session closes only the frames it opened: one already open on
/// the stage when the session began is left as it is, with what was done
/// in it.
#[test]
fn a_failed_session_leaves_a_frame_opened_before_it() {
    let (mut stage, blocks) = stage_of(1);
    let x = first_value(&stage, blocks[0]);
    stage.nodes.begin_frame();
    stage.begin_ssa_frame();
    let kept = stage
        .nodes
        .statements
        .alloc_with_id(|id| crate::StatementInfo {
            node: crate::LinkedListNode::new(id),
            parent: None,
            definition: TestLang::Return,
        });
    let failed: Result<(), crate::FinalizeError> = stage.try_with_builder(|b| {
        b.statement().definition(TestLang::Use(x)).new();
        Err(crate::FinalizeError::MalformedIR(Vec::new()))
    });
    failed.expect_err("the session fails");
    assert_eq!(stage.nodes.frames.len(), 1);
    assert!(stage.nodes.statements.get(kept).is_some());
    assert_eq!(stage.nodes.statements.len(), 3);
    stage
        .with_builder(|_| ())
        .expect("an empty session succeeds");
    assert_eq!(stage.nodes.frames.len(), 1);
    stage.commit_frames();
}
