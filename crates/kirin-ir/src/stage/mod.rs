mod action;
pub(crate) mod arenas;
mod dispatch;
mod error;
mod helpers;
pub(crate) mod info;
mod meta;
#[cfg(feature = "use-positions")]
pub(crate) mod positions;
mod program_impl;
mod slot;

pub use action::{StageAction, StageActionMut};
pub use arenas::Arenas as StageArenas;
pub use dispatch::{
    StageDispatch, StageDispatchMut, SupportsStageDispatch, SupportsStageDispatchMut,
};
pub use error::{StageDispatchMiss, StageDispatchRequiredError, StagePassError};
pub use info::StageInfo;
pub use meta::{HasStageInfo, StageMeta};
pub(crate) use slot::StageSlot;
pub use slot::StageStatus;

#[cfg(test)]
pub(crate) mod tests;
