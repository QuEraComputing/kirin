//! Library kinds and static constructor sets, for dialects to compose into
//! their own.

mod boolean;
mod function;
mod int;
mod unit;

pub use boolean::BoolStaticCon;
pub use function::FnStaticCon;
pub use int::{IntKind, IntKindT, IntStaticCon};
pub use unit::UnitStaticCon;
