use std::convert::Infallible;

use kirin_ir::{
    Block, CompileStage, Function, SSAValue, SpecializedFunction, StageStatus, StagedFunction,
    Statement, Symbol,
};
use thiserror::Error;

use crate::EnvIndex;

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum InterpreterError {
    #[error("invalid environment index {0:?}")]
    InvalidEnvIndex(EnvIndex),
    /// An [`EnvStore`](crate::EnvStore) never reuses indices, so it can hand
    /// out at most [`Id::MAX_SLOTS`](kirin_ir::Id::MAX_SLOTS) environments over
    /// its lifetime, freed ones included.
    #[error("environment store exhausted: every environment index has been allocated")]
    EnvironmentsExhausted,
    #[error("unbound SSA value {value} in environment {index:?}")]
    UnboundValue { index: EnvIndex, value: SSAValue },
    #[error("frame stack is empty")]
    EmptyFrameStack,
    #[error("missing stage {0:?}")]
    MissingStage(CompileStage),
    #[error("stage {0:?} is unavailable ({1:?}); a rewrite pass holds or poisoned it")]
    UnavailableStage(CompileStage, StageStatus),
    #[error("missing stage info for stage {0:?}")]
    MissingStageInfo(CompileStage),
    #[error("missing block info for block {0:?}")]
    MissingBlock(Block),
    #[error("digraph {graph:?} does not exist in stage {stage:?}")]
    MissingDiGraph {
        stage: CompileStage,
        graph: kirin_ir::DiGraph,
    },
    #[error("missing statement info for statement {0:?}")]
    MissingStatement(Statement),
    #[error("missing SSA value {0:?}")]
    MissingValue(SSAValue),
    #[error("missing function {0:?}")]
    MissingFunction(Function),
    #[error("function {function:?} has no staged function for stage {stage:?}")]
    MissingStagedFunction {
        function: Function,
        stage: CompileStage,
    },
    #[error("staged function {0:?} has no live specialization")]
    MissingSpecialization(StagedFunction),
    #[error("missing specialization record for {0:?}")]
    MissingSpecializationRecord(SpecializedFunction),
    #[error("staged function {function:?} has {count} live specializations")]
    AmbiguousSpecialization {
        function: StagedFunction,
        count: usize,
    },
    #[error("missing call symbol {0:?}")]
    MissingCallSymbol(Symbol),
    #[error("cfg has no entry block")]
    EmptyCFG,
    #[error("body {0:?} has no default walker in this engine")]
    NoDefaultWalker(crate::Body),
    #[error("digraph {0:?} has a cycle; the default walker only runs DAGs")]
    GraphHasCycle(kirin_ir::DiGraph),
    #[error("CFG control flow (jump/branch) inside a single-block or graph body")]
    CFGControlFlowInStructuredBody,
    #[error("block {0:?} fell through without a terminator effect")]
    BlockFellThrough(Block),
    #[error("yield outside of an enclosing scope at {0:?}")]
    UnexpectedYield(Statement),
    #[error("statement {0:?} is not callable")]
    NotCallable(Statement),
    #[error(
        "statement {0:?} has control flow or a body, which the conservative fallback cannot interpret"
    )]
    UnsupportedFallback(Statement),
    #[error("block argument arity mismatch at {block:?}: expected {expected}, got {actual}")]
    BlockArityMismatch {
        block: Block,
        expected: usize,
        actual: usize,
    },
    #[error("product arity mismatch: expected {expected}, got {actual}")]
    ProductArityMismatch { expected: usize, actual: usize },
    #[error("indeterminate branch condition")]
    IndeterminateBranch,
    #[error("loop step overflow")]
    LoopStepOverflow,
    #[error("fixpoint iteration limit exceeded")]
    FixpointDiverged,
    #[error("missing stage named {0:?}")]
    MissingStageName(String),
    #[error("missing function named {0:?}")]
    MissingFunctionName(String),
    #[error("expected a single function return value, got {0}")]
    ExpectedSingleReturn(usize),
    #[error("{0}")]
    Custom(&'static str),
}

impl From<Infallible> for InterpreterError {
    fn from(error: Infallible) -> Self {
        match error {}
    }
}
