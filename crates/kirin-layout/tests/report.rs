use kirin::prelude::*;
use kirin_layout::{IrLayout, Slots, StageReport};
use kirin_test_languages::GraphFunctionLanguage as Language;

#[test]
fn allocated_slots_include_tombstones() {
    let mut arena = Arena::<Statement, u32>::default();
    assert_eq!(Slots::measure(&arena).reserved_bytes(), 0);
    let dead = arena.alloc(1);
    let _live = arena.alloc(2);
    assert!(arena.delete(dead));
    let slots = Slots::measure(&arena);
    assert_eq!((slots.live, slots.deleted), (1, 1));
    assert_eq!(slots.spare + 2, arena.capacity());
    assert_eq!(
        slots.reserved_bytes(),
        arena.capacity() * size_of::<Item<u32>>()
    );
}

#[test]
fn real_slots_and_live_use_spills() {
    let mut program = Program::<StageInfo<Language>>::new();
    program
        .parse(
            "stage @test fn @main(i64, i64) -> i64;
    specialize @test fn @main(i64, i64) -> i64 cfg {
      ^entry(%a: i64, %b: i64) {
        %x = add %a, %a -> i64;
        %y = add %x, %a -> i64;
        ret %y;
      }
    }",
        )
        .unwrap();
    let stage = program
        .stage(program.stage_by_name("test").unwrap())
        .unwrap();
    let layout = IrLayout::of::<Language>();
    let usage = StageReport::measure(stage, |op| matches!(op, Language::Arith(_)));
    assert_eq!(usage.statements.live, 4);
    assert_eq!(usage.variants[&true], 2);
    assert_eq!(usage.ssa.live, 4);
    assert_eq!(usage.unresolved, 0);
    assert_eq!(usage.uses, 5);
    assert_eq!(usage.spilled_lists, 1);
    assert!(usage.spilled_bytes >= 3 * layout.use_edge.size());
    assert_eq!(layout.statement_slot, usage.statements.slot);
    assert_eq!(layout.ssa_slot, usage.ssa.slot);
    assert_eq!(
        usage.ssa.slot.size(),
        size_of_val(stage.ssa_arena().iter().next().unwrap())
    );
    assert_eq!(layout.language.align(), align_of::<Language>());
    verify_derived(stage).unwrap();
}
