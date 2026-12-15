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
    let usage = StageReport::measure(stage);
    assert_eq!(usage.statements.live, 4);
    let arith = StageReport::variants(stage, |op| matches!(op, Language::Arith(_)));
    assert_eq!(arith[&true], 2);
    assert_eq!(usage.ssa.slots.live, 4);
    assert_eq!(usage.ssa.unresolved, 0);
    assert_eq!(usage.ssa.uses, 5);
    assert_eq!(usage.ssa.spills.lists, 1);
    assert!(usage.ssa.spills.bytes >= 3 * layout.use_edge.size());
    assert_eq!(layout.statement_slot, usage.statements.slot);
    assert_eq!(layout.ssa_slot, usage.ssa.slots.slot);
    assert_eq!(layout.block_slot, usage.blocks.slot);
    assert_eq!(usage.blocks.live, 1);
    assert_eq!(usage.cfgs.live, 1);
    assert_eq!(usage.staged_functions.live, 1);
    assert_eq!((usage.digraphs.live, usage.ungraphs.live), (0, 0));
    assert_eq!(usage.predecessors.lists, 0);
    assert_eq!(
        usage.ssa.slots.slot.size(),
        size_of_val(stage.ssa_arena().iter().next().unwrap())
    );
    assert!(usage.reserved_bytes() >= usage.statements.reserved_bytes() + usage.ssa.spills.bytes);
    assert_eq!(layout.language.align(), align_of::<Language>());
    verify_derived(stage).unwrap();

    let builder = BuilderStageInfo::from(stage.clone());
    let built = StageReport::measure(&builder);
    assert_eq!(built.statements.live, usage.statements.live);
    assert_eq!((built.ssa.slots.live, built.ssa.uses), (4, 5));
    assert_eq!(built.ssa.unresolved, 0);
}

#[test]
fn variant_names_follow_wrapped_variants() {
    #[derive(Debug)]
    #[allow(dead_code)]
    enum Inner {
        Add { lhs: u8 },
        Raw(u8),
    }
    #[derive(Debug)]
    #[allow(dead_code)]
    enum Outer {
        Arith(Inner),
        Unit,
        Number(u8),
    }
    let name = StageReport::variant_name;
    assert_eq!(name(&Outer::Arith(Inner::Add { lhs: 1 })), "Arith::Add");
    assert_eq!(name(&Outer::Arith(Inner::Raw(1))), "Arith::Raw");
    assert_eq!(name(&Outer::Unit), "Unit");
    assert_eq!(name(&Outer::Number(3)), "Number");
}
