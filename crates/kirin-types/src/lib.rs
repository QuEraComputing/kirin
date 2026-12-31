//! Kirin's static type system: kinds, static terms and kind checking.
//!
//! The `serde` feature covers only the ids ([`StaticTermId`], [`StaticVarId`]).
//! Terms and the [`Statics`] that own them cannot be serialized yet.

mod display;
mod error;
mod kinds;
mod statics;

pub use error::{KindError, SigError};
pub use kinds::{BoolStaticCon, FnStaticCon, IntKind, IntKindT, IntStaticCon, UnitStaticCon};
pub use statics::{
    BaseKind, Callee, FunctionSig, HasTypeSig, Implicit, IndexKind, Kind, KindValue, Project,
    SigContext, StatementSig, StaticCon, StaticRole, StaticSig, StaticTerm, StaticTermId,
    StaticVar, StaticVarId, Statics, TypeSig,
};
