//! Statics: kinds, static constructors, and static terms.

mod check;
mod reduce;
mod sig;
mod subst;
mod term;

pub use sig::{HasTypeSig, StatementSig, TypeSig};
pub use term::{
    BaseKind, IndexKind, Kind, KindValue, Project, StaticCon, StaticSig, StaticTerm, StaticTermId,
    StaticVar, StaticVarId, Statics,
};
