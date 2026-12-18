//! Concrete execution: single-path evaluation over runtime values.

pub(crate) mod frames;
pub(crate) mod interp;
mod rule_linker;
mod rules;

pub use frames::{
    BlockFrame, BodyFrameEntry, CFGFrame, CallBodyTraversal, CallFrame, CallRequest, Completion,
    DefaultCallBodyTraversal, DiGraphFrame,
};
pub use interp::{ConcreteInterpreter, ConcreteInterpreterCore};
pub use rule_linker::RuleLinker;
pub use rules::{ConcreteRules, ConcreteStep};
mod prepared;
pub use prepared::PreparedRules;
