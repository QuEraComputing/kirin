//! Integers: an index kind with literals, linear arithmetic, comparison, and
//! the singleton type of an integer.

use std::fmt;

use crate::{BaseKind, IndexKind, Kind, KindValue, Project, StaticCon, StaticSig};

/// `int`: an index kind, introduced like any user-defined base kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntKind;

/// The type that values of kind `int` evaluate to.
/// Wraps around `i64` so other dialect kinds can also use `i64` as their `T`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntKindT(pub i64);

impl fmt::Display for IntKindT {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl IndexKind for IntKind {
    type T = IntKindT;

    fn kind_of(_: &IntKindT) -> Self {
        IntKind
    }

    fn name(&self) -> &'static str {
        "int"
    }
}

/// Integer index terms: literals, linear arithmetic, comparison, and the
/// singleton type of an integer. Equality
/// is [`BoolStaticCon::Equal`](crate::BoolStaticCon::Equal).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum IntStaticCon {
    /// `+ : (int, int) ⇒ int`
    Add,
    /// `- : (int, int) ⇒ int`
    Sub,
    /// `k · _ : (int) ⇒ int`,
    /// multiplication by a literal only, so arithmetic stays linear.
    Mul(i64),
    /// `≥ : (int, int) ⇒ bool`
    Geq,
    /// `int : (int) ⇒ type`, the type of runtime int parameterized their value
    IntOf,
}

impl<S> StaticSig<S> for IntStaticCon
where
    S: IndexKind + From<IntKind>,
    S::T: From<IntKindT> + Project<IntKindT>,
{
    fn signature(&self) -> StaticCon<S> {
        let int = BaseKind::Index(S::from(IntKind));
        let arg = Kind::Base(int);
        match self {
            Self::Add | Self::Sub => StaticCon {
                args: vec![arg, arg],
                result: int,
            },
            Self::Mul(_) => StaticCon {
                args: vec![arg],
                result: int,
            },
            Self::Geq => StaticCon {
                args: vec![arg, arg],
                result: BaseKind::Bool,
            },
            Self::IntOf => StaticCon {
                args: vec![arg],
                result: BaseKind::Type,
            },
        }
    }

    fn eval(&self, args: &[KindValue<S::T>]) -> Option<KindValue<S::T>> {
        let int = |value: &KindValue<S::T>| value.project::<IntKindT>().map(|n| n.0);
        let ext = |n: i64| KindValue::Index(IntKindT(n).into());
        match (self, args) {
            (Self::Add, [a, b]) => int(a)?.checked_add(int(b)?).map(ext),
            (Self::Sub, [a, b]) => int(a)?.checked_sub(int(b)?).map(ext),
            (Self::Mul(k), [a]) => k.checked_mul(int(a)?).map(ext),
            (Self::Geq, [a, b]) => Some(KindValue::Bool(int(a)? >= int(b)?)),
            // `int(n)` is a type, not a value
            (Self::IntOf, _) => None,
            _ => unreachable!("`eval` takes one value per argument of `signature`"),
        }
    }
}

impl fmt::Display for IntStaticCon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Add => f.write_str("+"),
            Self::Sub => f.write_str("-"),
            Self::Mul(k) => write!(f, "{k}·"),
            Self::Geq => f.write_str("≥"),
            Self::IntOf => f.write_str("int"),
        }
    }
}

#[cfg(feature = "parser")]
mod parser {
    use kirin_chumsky::{BoxedParser, HasParser, Token, TokenInput, chumsky::prelude::*};

    use super::IntKindT;

    /// An `int` literal, e.g. `-3`.
    impl<'t> HasParser<'t> for IntKindT {
        type Output = Self;

        fn parser<I>() -> BoxedParser<'t, I, Self>
        where
            I: TokenInput<'t>,
        {
            select! { Token::Int(digits) => digits }
                .try_map(|digits, span| {
                    digits
                        .parse()
                        .map(IntKindT)
                        .map_err(|_| Rich::custom(span, "integer literal out of range"))
                })
                .labelled("integer")
                .boxed()
        }
    }
}
