//! Exercise the same high-fanout edit sequence with both use stores.
mod common;

use common::{BuilderDialect, TestType, new_stage};
use kirin_ir::{GetInfo, Rewriter, SSAValue, Use, verify_derived};

#[test]
fn repeated_operands_and_yields_survive_swaps_bulk_moves_and_finalization() {
    let mut b = new_stage();
    let x = b.block_argument().index(0);
    let readers: Vec<_> = (0..512)
        .map(|_| b.statement().definition(BuilderDialect::Add(x, x)).new())
        .collect();
    let block = readers
        .iter()
        .fold(
            b.block().argument(TestType::I32).argument(TestType::I32),
            |block, &stmt| block.stmt(stmt),
        )
        .new();
    let mut stage = b.finalize().unwrap();
    let [x, y] = std::array::from_fn(|i| SSAValue::from(block.expect_info(&stage).arguments()[i]));
    let graph = stage
        .with_builder(|b| b.digraph().yield_value(x).yield_value(x).new())
        .unwrap();
    {
        let mut rw = Rewriter::new(&mut stage);
        for &stmt in &readers[..64] {
            assert_eq!(rw.replace_operand(stmt, 1, y).unwrap(), x);
            verify_derived(rw.stage()).unwrap();
        }
        // The last yield was swapped into the first vacated operand slot.
        assert_eq!(rw.replace_yield(graph, 1, y).unwrap(), x);
        assert_eq!(rw.replace_yield(graph, 1, x).unwrap(), y);
        verify_derived(rw.stage()).unwrap();
    }
    // Insert before trailing graph yields, then edit those same slots.
    let reader = stage
        .with_builder(|b| {
            let reader = b.statement().definition(BuilderDialect::Use(x)).new();
            b.block().stmt(reader).new();
            reader
        })
        .unwrap();
    verify_derived(&stage).unwrap();
    let mut rw = Rewriter::new(&mut stage);
    assert_eq!(rw.replace_operand(reader, 0, y).unwrap(), x);
    assert_eq!(rw.replace_yield(graph, 1, y).unwrap(), x);
    for &stmt in &readers[..64] {
        assert_eq!(rw.replace_operand(stmt, 1, x).unwrap(), y);
    }
    for &stmt in &readers[64..128] {
        assert_eq!(rw.replace_operand(stmt, 0, y).unwrap(), x);
    }
    verify_derived(rw.stage()).unwrap();
    let moved = rw
        .replace_uses_if(x, y, |_, site| {
            matches!(site, Use::StatementOperand { index: 1, .. })
        })
        .unwrap();
    assert_eq!(moved, 512);
    verify_derived(rw.stage()).unwrap();
    assert_eq!(rw.replace_all_uses(y, x).unwrap(), 578);
    verify_derived(rw.stage()).unwrap();
    for &stmt in &readers {
        rw.erase_statement(stmt).unwrap();
    }
    verify_derived(rw.stage()).unwrap();
    assert_eq!(x.expect_info(rw.stage()).uses().len(), 3);
}
