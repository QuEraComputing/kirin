mod display;
mod error;
mod infer;
mod sorts;
mod statics;
mod theory;

pub use error::{InferError, SigError, SortError, TypeExprError};
pub use infer::{
    Constraint, FunctionTyping, IndexKind, IndexVar, Inference, Inferred, Residue, Simplified,
};
pub use sorts::{BoolStaticCon, FnStaticCon, IntSort, IntSortT, IntStaticCon, UnitStaticCon};
pub use statics::{
    BaseSort, Callee, FunctionSig, HasTypeSig, Implicit, IndexSort, Project, SigContext, Sort,
    SortValue, StatementSig, StaticCon, StaticRole, StaticSig, StaticTerm, StaticTermId, StaticVar,
    StaticVarId, Statics, TypeExpr, TypeSig,
};
pub use theory::{BaseTheory, Goal, Sequent, Theory, Verdict};
