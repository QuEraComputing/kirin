use kirin_ir::{
    Block, CompileStage, Function, Product, SSAValue, SpecializedFunction, StagedFunction, Symbol,
};

use crate::InterpreterError;

/// The closed forward control algebra a statement produces.
///
/// Atomic statements read operands, write results, and return [`SparseForwardEffect::Next`].
/// Control statements name successor edges, calls, or returns; the engine owns
/// how each is driven. Structured dialects do **not** get a framework "scope"
/// concept: when a statement needs to run a sub-computation it [pushes a
/// frame](SparseForwardEffect::Push) it owns (or is handed by the engine), so all
/// structured traversal lives in dialect/engine frames, never in this enum.
///
/// `F` is the engine's child-continuation representation. Concrete
/// configurations currently use their private frame-stack-item type directly;
/// whether to introduce a distinct child-request vocabulary is deliberately
/// deferred until the backward engines' continuation needs are understood.
/// Ordinary dialect rules never name `F`: they only build the frame-free
/// variants, so `F` is inferred from `I::Effect`. Only a dialect whose operations
/// own structured traversal (e.g. `kirin-scf`'s `scf.if`/`scf.for`) builds
/// [`Push`](SparseForwardEffect::Push), carrying a frame **it owns**. The framework has
/// no "explore alternatives" effect: a dialect frame that needs to explore
/// several bodies pushes them one at a time and joins their results itself.
pub enum SparseForwardEffect<V, F, E = InterpreterError> {
    /// Statement done; continue with the next statement.
    Next,
    /// End this path. Concrete execution reports the carried error.
    Trap(E),
    /// Unconditional transfer to a block in the current CFG.
    Jump(Edge<V>),
    /// Conditional transfer whose condition is undecided in the value domain.
    Branch(Vec<Edge<V>>),
    /// Invoke a function through the engine's [`Linker`](crate::Linker).
    Call(CallEffect<V>),
    /// Terminate the innermost enclosing body block with carried values
    /// (the message a structured-body frame waits for).
    Yield(Product<V>),
    /// Return from the enclosing function, unwinding inline frames.
    Return(Product<V>),
    /// Run a sub-computation by pushing a dialect-owned `frame`; when it
    /// finishes, its values land in `results`. This is the frame-push /
    /// delegation effect that replaces any framework "enter a scope" concept:
    /// the pushed `frame` is whatever traversal the dialect decided on, opaque
    /// to this enum.
    Push {
        frame: F,
        results: Product<SSAValue>,
    },
}

/// A control-flow edge: target block plus the values for its parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge<V> {
    pub target: Block,
    pub args: Product<V>,
}

impl<V> Edge<V> {
    pub fn new(target: Block, args: Product<V>) -> Self {
        Self { target, args }
    }
}

/// A function invocation request. Resolution is the engine's job, via its
/// [`Linker`](crate::Linker) component.
pub struct CallEffect<V> {
    /// What to call.
    pub callee: Callee,
    /// Optional explicit lookup stage (e.g. staged calls); defaults to the
    /// caller's stage. The linker may select a different target stage.
    pub stage: Option<CompileStage>,
    /// Values supplied to the call boundary, in the analysis direction.
    /// Forward/concrete: function argument values. Backward: facts requested
    /// on function results (for example, result demands), not argument values.
    pub inputs: Product<V>,
    /// Caller SSA slots receiving the boundary response, not returned values.
    /// Forward/concrete: call result slots to bind. Backward: call argument
    /// slots on which to raise the callee's parameter facts. These are outputs
    /// of the boundary request, not necessarily outputs of the function.
    pub outputs: Product<SSAValue>,
}

/// Callee designators understood by [`Linker`](crate::Linker)s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Callee {
    /// A stage-local symbol, resolved through the symbol table.
    Named(Symbol),
    /// A program-level function.
    Function(Function),
    /// A staged function.
    Staged(StagedFunction),
    /// A fully specialized function.
    Specialized(SpecializedFunction),
}

impl From<Symbol> for Callee {
    fn from(symbol: Symbol) -> Self {
        Self::Named(symbol)
    }
}
