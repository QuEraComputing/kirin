use kirin_arith::Arith;
use kirin_cf::ControlFlow;
use kirin_function::{Call, CallLike, Function, Lexical, Lifted, Return};
use kirin_interpreter::Callee;
use kirin_ir::{Block, CompileStage, CompileTimeValue, IsPure};
use kirin_scf::{StructuredControlFlow, Yield};

/// The proof obligation contributed by a dialect operation.
pub enum PurityRule {
    /// Terminates and is observable only through its results.
    Local,
    /// No proof is available for this operation.
    Unknown,
    /// Result-only arithmetic whose totality depends on the execution policy.
    Arithmetic,
    /// A direct call. The scanner reads arity from the operation's operands and
    /// results. An explicit stage overrides the caller's stage.
    Call(Callee, Option<CompileStage>),
    /// A total, effect-free transfer to one of the declared CFG successors.
    Branch,
    /// The callable returns to its caller.
    Return,
    /// A structured block returns to its owning operation.
    Yield,
    /// The operation is locally pure and invokes only the listed blocks.
    /// It guarantees termination if those blocks terminate.
    Regions(Vec<Block>),
}

/// Language-specific interpretation of operations for the purity proof.
///
/// Wrapper languages delegate special operations to their wrapped rules.
/// Ordinary operations can use [`PurityRule::from_is_pure`].
pub trait PurityOp: IsPure {
    fn purity_rule(&self) -> PurityRule {
        PurityRule::from_is_pure(self)
    }
}

impl PurityRule {
    pub fn from_is_pure(op: &(impl IsPure + ?Sized)) -> Self {
        if op.is_pure() {
            Self::Local
        } else {
            Self::Unknown
        }
    }
}

impl<T: CompileTimeValue> PurityOp for Arith<T> {
    fn purity_rule(&self) -> PurityRule {
        match self {
            Arith::Add { .. }
            | Arith::Sub { .. }
            | Arith::Mul { .. }
            | Arith::Neg { .. }
            | Arith::Div { .. }
            | Arith::Rem { .. } => PurityRule::Arithmetic,
            _ => PurityRule::Unknown,
        }
    }
}

impl<T: CompileTimeValue> PurityOp for Call<T> {
    fn purity_rule(&self) -> PurityRule {
        match self {
            Self::Named(call) => PurityRule::Call(Callee::Named(call.target()), call.stage()),
            Self::Function(call) => PurityRule::Call(Callee::Function(call.target()), call.stage()),
            Self::Staged(call) => PurityRule::Call(Callee::Staged(call.target()), call.stage()),
            Self::Specialized(call) => {
                PurityRule::Call(Callee::Specialized(call.target()), call.stage())
            }
        }
    }
}

impl<T: CompileTimeValue> PurityOp for Return<T> {
    fn purity_rule(&self) -> PurityRule {
        PurityRule::Return
    }
}

impl<T: CompileTimeValue> PurityOp for Function<T> {
    fn purity_rule(&self) -> PurityRule {
        // Defining a function does not execute its body.
        PurityRule::Local
    }
}

impl<T: CompileTimeValue> PurityOp for Lexical<T> {
    fn purity_rule(&self) -> PurityRule {
        match self {
            Self::Call(op) => op.purity_rule(),
            Self::Return(op) => op.purity_rule(),
            Self::Function(op) => op.purity_rule(),
            Self::Lambda(_) => PurityRule::Unknown,
        }
    }
}

impl<T: CompileTimeValue> PurityOp for Lifted<T> {
    fn purity_rule(&self) -> PurityRule {
        match self {
            Self::Call(op) => op.purity_rule(),
            Self::Return(op) => op.purity_rule(),
            Self::Function(op) => op.purity_rule(),
            Self::Bind(_) => PurityRule::Unknown,
        }
    }
}

impl<T: CompileTimeValue> PurityOp for ControlFlow<T> {
    fn purity_rule(&self) -> PurityRule {
        match self {
            Self::Branch { .. } | Self::ConditionalBranch { .. } => PurityRule::Branch,
            _ => PurityRule::Unknown,
        }
    }
}

impl<T: CompileTimeValue> PurityOp for Yield<T> {
    fn purity_rule(&self) -> PurityRule {
        PurityRule::Yield
    }
}

impl<T: CompileTimeValue> PurityOp for StructuredControlFlow<T> {
    fn purity_rule(&self) -> PurityRule {
        match self {
            Self::If(op) => PurityRule::Regions(vec![op.then_block(), op.else_block()]),
            Self::For(_) => PurityRule::Unknown,
            Self::Yield(op) => op.purity_rule(),
        }
    }
}
