//! Expand the exported macro as a downstream caller without importing Id.
kirin_ir::identifier! { struct LocalId }

#[test]
fn typed_ids_keep_a_compact_none_and_stable_slot_numbers() {
    assert_eq!(size_of::<LocalId>(), 4);
    assert_eq!(size_of::<Option<LocalId>>(), 4);
    assert_eq!(size_of::<Option<kirin_ir::Statement>>(), 4);
    assert_eq!(size_of::<Option<kirin_ir::SSAValue>>(), 4);
    let mut arena = kirin_ir::Arena::<LocalId, _>::default();
    let first = arena.alloc(10);
    assert_eq!(format!("{first:?}"), "LocalId(0)");
    assert!(arena.delete(first));
    let next = arena.alloc_with_id(|id| {
        assert_eq!(kirin_ir::Id::from(id).raw(), 1);
        20
    });
    assert_eq!(arena.len(), 2);
    assert!(arena.get(first).is_none());
    assert_eq!(*arena[next], 20);
}
