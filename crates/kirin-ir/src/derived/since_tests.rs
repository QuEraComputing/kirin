//! Which slots an unchecked finalization derives, so a `with_builder` call
//! costs what it builds rather than the size of the stage.

use super::Since;
use crate::testing::dialect::{TestLang, TestType, new_stage};
use crate::{Block, BuilderStageInfo, SSAValue, StageInfo};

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
    build: impl FnOnce(&mut BuilderStageInfo<TestLang>),
) -> Since {
    let mut builder = BuilderStageInfo::from(stage);
    build(&mut builder);
    Since::incremental(&StageInfo {
        nodes: builder.nodes,
        ssas: builder.ssas.into_finished(),
    })
}

fn first_value(stage: &StageInfo<TestLang>, block: Block) -> SSAValue {
    stage.nodes.blocks[block].arguments[0].into()
}

#[test]
fn adding_ir_derives_only_what_was_added() {
    let (stage, blocks) = stage_of(100);
    let x = first_value(&stage, blocks[0]);
    let (ssas, statements) = (stage.ssas.len(), stage.nodes.statements.len());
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
        b.statements[reader].definition = TestLang::Use(x);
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
        b.nodes.statements.items[crate::arena::Id::from(reader).raw()].parent =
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
    assert_eq!(since.ssas, stage.ssas.len());
}
