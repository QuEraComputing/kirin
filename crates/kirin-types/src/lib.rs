mod display;
mod error;
mod kinds;
mod statics;

pub use error::KindError;
pub use kinds::{BoolStaticCon, FnStaticCon, IntKind, IntKindT, IntStaticCon, UnitStaticCon};
pub use statics::{
    BaseKind, HasTypeSig, IndexKind, Kind, KindValue, Project, StatementSig, StaticCon, StaticSig,
    StaticTerm, StaticTermId, StaticVar, StaticVarId, Statics, TypeSig,
};
