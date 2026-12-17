mod display;
mod error;
mod infer;
mod kinds;
mod statics;
mod theory;

pub use error::{InferError, KindError, SigError, TypeExprError};
pub use infer::{
    Constraint, FunctionTyping, IndexRole, IndexVar, Inference, Inferred, Residue, Simplified,
};
pub use kinds::{BoolStaticCon, FnStaticCon, IntKind, IntKindT, IntStaticCon, UnitStaticCon};
pub use statics::{
    BaseKind, Callee, FunctionSig, HasTypeSig, Implicit, IndexKind, Kind, KindValue, Project,
    SigContext, StatementSig, StaticCon, StaticRole, StaticSig, StaticTerm, StaticTermId,
    StaticVar, StaticVarId, Statics, TypeExpr, TypeSig,
};
pub use theory::{BaseTheory, Goal, Sequent, Theory, Verdict};
