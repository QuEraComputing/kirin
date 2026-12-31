//! Booleans: literals, propositional connectives, equality, and the singleton
//! type of a proposition, over the built-in kind `bool`.

use std::fmt;

use crate::{BaseKind, IndexKind, Kind, KindValue, StaticCon, StaticSig};

/// Boolean static terms. `bool` is a built-in kind, so unlike `int` there is
/// no base kind to contribute, only constructors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoolStaticCon<S> {
    /// `¬ : (bool) ⇒ bool`
    Not,
    /// `∧ : (bool, bool) ⇒ bool`
    And,
    /// `∨ : (bool, bool) ⇒ bool`
    Or,
    /// `⇒ : (bool, bool) ⇒ bool`
    Implies,
    /// `= : (σ, σ) ⇒ bool`, equality at the base kind `σ`: one constructor
    /// per base kind. An index kind decides when two of its literals are equal,
    /// see [`IndexKind::literals_equal`]. Lists have no equality.
    Equal(BaseKind<S>),
    /// `bool : (bool) ⇒ type`, the singleton type of the boolean `B`: branching
    /// on its value establishes `B` in one arm and `¬B` in the other.
    BoolOf,
}

impl<S: IndexKind> StaticSig<S> for BoolStaticCon<S> {
    fn signature(&self) -> StaticCon<S> {
        let (args, result) = match *self {
            Self::Not => (vec![BaseKind::Bool], BaseKind::Bool),
            Self::And | Self::Or | Self::Implies => {
                (vec![BaseKind::Bool, BaseKind::Bool], BaseKind::Bool)
            }
            Self::Equal(kind) => (vec![kind, kind], BaseKind::Bool),
            Self::BoolOf => (vec![BaseKind::Bool], BaseKind::Type),
        };
        StaticCon {
            args: args.into_iter().map(Kind::Base).collect(),
            result,
        }
    }

    fn eval(&self, args: &[KindValue<S::T>]) -> Option<KindValue<S::T>> {
        let value = match (self, args) {
            (Self::Not, [p]) => !p.as_bool()?,
            // `&` and `|` don't short-circuit, so both kinds are checked
            (Self::And, [p, q]) => p.as_bool()? & q.as_bool()?,
            (Self::Or, [p, q]) => p.as_bool()? | q.as_bool()?,
            (Self::Implies, [p, q]) => !p.as_bool()? | q.as_bool()?,
            (Self::Equal(kind), [a, b]) if a.kind() == *kind && b.kind() == *kind => match (a, b) {
                (KindValue::Index(a), KindValue::Index(b)) => S::literals_equal(a, b)?,
                _ => a == b,
            },
            // `bool(B)` is a type, not a value, or `args` don't fit
            _ => return None,
        };
        Some(KindValue::Bool(value))
    }
}

impl<S> fmt::Display for BoolStaticCon<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Not => "¬",
            Self::And => "∧",
            Self::Or => "∨",
            Self::Implies => "⇒",
            Self::Equal(_) => "=",
            Self::BoolOf => "bool",
        })
    }
}
