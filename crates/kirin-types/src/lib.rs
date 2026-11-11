mod display;
mod error;
mod statics;

pub use error::KindError;
pub use statics::{
    IndexKind, Kind, KindValue, Project, StaticCon, StaticSig, StaticTerm, StaticTermId, StaticVar,
    StaticVarId, Statics,
};
