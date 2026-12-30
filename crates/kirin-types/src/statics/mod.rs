//! Statics: kinds, static constructors, and static terms.

mod check;
mod map;
mod reduce;
mod subst;
mod term;
mod traverse;

pub use term::{
    BaseKind, IndexKind, Kind, KindValue, Project, StaticCon, StaticSig, StaticTerm, StaticTermId,
    StaticVar, StaticVarId, Statics,
};
