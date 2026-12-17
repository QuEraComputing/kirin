//! Capacity is only a hint. It may not create, renumber, or invalidate items.
mod common;

use common::{BuilderDialect, any_sig, new_stage};
use kirin_ir::{Program, StageCapacity, StageInfo, verify_derived};

#[test]
fn reservation_preserves_names_and_live_stage_metadata() {
    let mut program = Program::<StageInfo<BuilderDialect>>::new();
    program.reserve_functions(4);
    assert!(program.function_arena().is_empty());
    let id = program.function().name("f").new().unwrap();
    let sym = program.lookup_symbol("f").unwrap();
    program.reserve_functions(64);
    assert_eq!(program.function_by_name(sym), Some(id));
    assert_eq!(program.lookup_symbol("f"), Some(sym));

    let every = |n| StageCapacity {
        staged_functions: n,
        statements: n,
        ssas: n,
        blocks: n,
        cfgs: n,
        digraphs: n,
        ungraphs: n,
        symbols: n,
    };
    let mut builder = new_stage();
    builder.reserve(every(4));
    assert!(builder.staged_function_arena().is_empty());
    assert!(builder.statement_arena().is_empty());
    let decl = builder
        .staged_function()
        .name(sym)
        .signature(any_sig())
        .new()
        .unwrap();
    let graph = builder.digraph().name("g").new();
    let block = builder.block().name("b").new();
    builder.reserve(every(128));
    let stage = builder.finalize().unwrap();
    assert!(stage.digraph_arena().get(graph).is_some());
    assert!(stage.block_arena().get(block).is_some());
    verify_derived(&stage).unwrap();
    for mut s in [stage.clone(), stage] {
        s.with_builder(|builder| {
            builder.reserve(StageCapacity {
                staged_functions: 1024,
                ..StageCapacity::default()
            });
            let err = builder
                .staged_function()
                .name(sym)
                .signature(any_sig())
                .new()
                .unwrap_err();
            assert_eq!(err.conflicting, [decl]);
        })
        .unwrap();
    }
}
