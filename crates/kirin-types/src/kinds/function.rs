//! Function types, for a dialect whose values are functions (e.g. closures).

use std::fmt;

use crate::{BaseKind, IndexKind, Kind, KindValue, StaticCon, StaticSig};

/// `Fn : ([type], [type]) ⇒ type`, the type `Fn(T̄, Ū)` of a function value
/// taking arguments `T̄` and returning results `Ū`.
///
/// It works for every index kind `S`, so a call to [`StaticSig::eval`] has to
/// name `S`: `StaticSig::<IntKind>::eval(&FnStaticCon, args)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FnStaticCon;

impl<S: IndexKind> StaticSig<S> for FnStaticCon {
    fn signature(&self) -> StaticCon<S> {
        let types = Kind::Seq(BaseKind::Type);
        StaticCon {
            args: vec![types, types],
            result: BaseKind::Type,
        }
    }

    /// A function type is a type, not a value.
    fn eval(&self, _: &[KindValue<S::T>]) -> Option<KindValue<S::T>> {
        None
    }
}

impl fmt::Display for FnStaticCon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Fn")
    }
}
