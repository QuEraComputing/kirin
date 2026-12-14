mod driver;
mod elaborate;
mod generalize;
mod inferred;
mod simplify;
mod typing;

pub use driver::Inference;
pub use inferred::Inferred;
pub use simplify::{Residue, Simplified};
pub use typing::{Constraint, FunctionTyping, IndexKind, IndexVar};
