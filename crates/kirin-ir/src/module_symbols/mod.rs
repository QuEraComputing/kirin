mod reference;
mod resolve;
#[cfg(feature = "serde")]
mod serde;

pub use reference::{HasModuleSymbols, ModuleSymbolRef};
pub use resolve::ModuleSymbolError;
