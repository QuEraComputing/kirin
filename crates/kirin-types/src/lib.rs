mod display;
mod error;
mod kinds;
mod statics;

pub use error::{KindError, SigError, TypeExprError};
pub use kinds::{BoolStaticCon, FnStaticCon, IntKind, IntKindT, IntStaticCon, UnitStaticCon};
pub use statics::{
    BaseKind, Callee, FunctionSig, HasTypeSig, Implicit, IndexKind, Kind, KindValue, Project,
    SigContext, StatementSig, StaticCon, StaticRole, StaticSig, StaticTerm, StaticTermId,
    StaticVar, StaticVarId, Statics, TypeExpr, TypeSig,
};
