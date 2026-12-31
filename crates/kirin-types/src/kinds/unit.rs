//! The unit type, for a dialect with a value that carries no information.

use std::fmt;

use crate::{BaseKind, IndexKind, KindValue, StaticCon, StaticSig};

/// `unit : () ⇒ type`, the type with a single value. A function of type
/// `Fn([], [unit])` returns that value, one of type `Fn([], [])` returns none.
///
/// It works for every index kind `S`, so a call to [`StaticSig::eval`] has to
/// name `S`: `StaticSig::<IntKind>::eval(&UnitStaticCon, args)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UnitStaticCon;

impl<S: IndexKind> StaticSig<S> for UnitStaticCon {
    fn signature(&self) -> StaticCon<S> {
        StaticCon {
            args: vec![],
            result: BaseKind::Type,
        }
    }

    /// `unit` is a type, not a value.
    fn eval(&self, _: &[KindValue<S::T>]) -> Option<KindValue<S::T>> {
        None
    }
}

impl fmt::Display for UnitStaticCon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unit")
    }
}
