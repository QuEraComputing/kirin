//! Statics: kinds, static constructors, and static terms.

mod check;
mod reduce;
mod subst;
mod term;

pub use term::{
    BaseKind, IndexKind, Kind, KindValue, Project, StaticCon, StaticSig, StaticTerm, StaticTermId,
    StaticVar, StaticVarId, Statics,
};
