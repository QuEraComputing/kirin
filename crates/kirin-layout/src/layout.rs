use kirin_ir::{BlockInfo, Dialect, Item, SSAInfo, StatementInfo, Use};
use std::alloc::Layout;

/// ABI measurements of a concrete composition, including arena slot wrappers.
/// Use [`Layout::new`] on individual payload types and alternative compositions.
/// Every other arena's slot layout is reported by its [`Slots`](crate::Slots).
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct IrLayout {
    pub language: Layout,
    pub statement_slot: Layout,
    pub ssa_slot: Layout,
    pub block_slot: Layout,
    pub use_edge: Layout,
}

impl IrLayout {
    pub const fn of<L: Dialect>() -> Self {
        Self {
            language: Layout::new::<L>(),
            statement_slot: Layout::new::<Item<StatementInfo<L>>>(),
            ssa_slot: Layout::new::<Item<Option<SSAInfo<L>>>>(),
            block_slot: Layout::new::<Item<BlockInfo<L>>>(),
            use_edge: Layout::new::<Use>(),
        }
    }
}
