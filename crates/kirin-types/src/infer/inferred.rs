use crate::{FunctionTyping, Simplified};

/// A collection of data that inference found for one function.
#[derive(Clone, Debug)]
pub struct Inferred {
    /// The function's typing, as elaboration built it.
    pub typing: FunctionTyping,
    /// What simplification found: the bindings, the open unknowns, the
    /// guards and the checks.
    pub simplified: Simplified,
}
