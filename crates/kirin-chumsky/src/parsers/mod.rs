//! Parser combinators for common syntax patterns.

mod blocks;
pub(crate) mod dispatch;
mod function_type;
mod graphs;
mod identifiers;
mod return_types;
pub(crate) mod routing;
mod value_lists;
mod values;

pub use blocks::*;
pub use function_type::*;
pub use graphs::*;
pub use identifiers::*;
pub use return_types::*;
pub use value_lists::*;
pub use values::*;
mod regions;
pub use regions::*;
