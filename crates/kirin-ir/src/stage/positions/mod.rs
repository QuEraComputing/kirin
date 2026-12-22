mod index;
mod removal;
mod table;
mod tracking;

pub(crate) use index::UseIndex;
pub(crate) use table::Positions;
pub(crate) use tracking::{PREFIX, PROMOTE};

#[cfg(test)]
mod tests;
