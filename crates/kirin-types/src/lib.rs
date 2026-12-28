mod display;
mod error;
mod kinds;
mod statics;

pub use error::KindError;
pub use kinds::{BoolStaticCon, IntKind, IntKindT, IntStaticCon};
pub use statics::{
    BaseKind, IndexKind, Kind, KindValue, Project, StaticCon, StaticSig, StaticTerm, StaticTermId,
    StaticVar, StaticVarId, Statics,
};
