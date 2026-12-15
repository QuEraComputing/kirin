mod removal;
mod table;
mod tracking;

pub(crate) use removal::remove_linear;
pub(crate) use table::Positions;
pub(crate) use tracking::{PREFIX, PROMOTE};

#[cfg(test)]
mod tests;
