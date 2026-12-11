//! The sparse forward abstract engine (`Sem = ForwardEval` by default):
//! constant propagation, interval analysis — the value domain, not the key,
//! distinguishes them.

mod analysis;
pub(crate) mod frames;
pub(crate) mod interp;

pub use analysis::{JoinThenWiden, SparseForwardAnalysis, WideningStrategy};
pub use frames::{
    AbstractBlockFrame, AbstractCallFrame, AbstractCompletion, AbstractDiGraphFrame,
    StandardAbstractFrame,
};
pub use interp::{SparseForwardInterpreter, SparseForwardTransfer};
