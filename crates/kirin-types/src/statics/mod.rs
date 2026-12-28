//! Statics: kinds, static constructors, and static terms.

mod check;
mod term;
mod traverse;

pub use term::{
    IndexKind, Kind, KindValue, Project, StaticCon, StaticSig, StaticTerm, StaticTermId, StaticVar,
    StaticVarId, Statics,
};
