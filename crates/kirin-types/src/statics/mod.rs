//! Statics: sorts, static constructors, and static terms.

mod check;
mod reduce;
mod sig;
mod subst;
mod term;
mod type_expr;

pub use sig::{
    Callee, FunctionSig, HasTypeSig, Implicit, SigContext, StatementSig, StaticRole, TypeSig,
};
pub use term::{
    BaseSort, IndexSort, Project, Sort, SortValue, StaticCon, StaticSig, StaticTerm, StaticTermId,
    StaticVar, StaticVarId, Statics,
};
pub use type_expr::TypeExpr;
