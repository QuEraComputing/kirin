//! Opt-in diagnostics. Sizes describe this compiler and target. Reserved
//! payload bytes exclude allocator overhead and nested allocations.
#![forbid(unsafe_code)]

mod layout;
mod slots;
mod stage;

pub use kirin_ir::ListStorage;
pub use layout::IrLayout;
pub use slots::Slots;
pub use stage::{MeasuredStage, SsaStorage, StageReport};
