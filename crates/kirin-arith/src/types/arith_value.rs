use std::fmt::{Display, Formatter};
use std::hash::{Hash, Hasher};

use kirin::ir::{Dialect, Typeof};
use kirin::parsers::chumsky::prelude::*;
use kirin::parsers::{BoxedParser, DirectlyParsable, HasParser, PrettyPrint, Token, TokenInput};
use kirin::pretty::{ArenaDoc, DocAllocator, Document};

use super::ArithType;

/// Built-in compile-time numeric values paired with [`ArithType`].
///
/// This value enum is intended as a practical default for constants and simple
/// compile-time evaluation. It keeps a one-to-one mapping with `ArithType` via
/// `Typeof<ArithType>`.
///
/// Parsing uses a simple heuristic:
/// - integer literals parse as `I64`
/// - float literals parse as `F64`
///
/// # Usage
///
/// ```rust,ignore
/// use kirin::ir::Typeof;
/// use kirin::parsers::parse_ast;
/// use kirin_arith::{ArithType, ArithValue};
///
/// let v = parse_ast::<ArithValue>("42").unwrap();
/// assert_eq!(v, ArithValue::I64(42));
/// assert_eq!(v.type_of(), ArithType::I64);
/// ```
///
/// If your language needs different literal defaults or value semantics, define
/// your own value enum and pair it with your own type lattice.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ArithValue {
    I8(i8),
    I16(i16),
    I32(i32),
    I64(i64),
    I128(#[cfg_attr(feature = "serde", serde(with = "super::serde::i128_decimal"))] i128),
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    U128(#[cfg_attr(feature = "serde", serde(with = "super::serde::u128_decimal"))] u128),
    F32(#[cfg_attr(feature = "serde", serde(with = "super::serde::f32_bits"))] f32),
    F64(#[cfg_attr(feature = "serde", serde(with = "super::serde::f64_bits"))] f64),
}

impl PartialEq for ArithValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (ArithValue::I8(lhs), ArithValue::I8(rhs)) => lhs == rhs,
            (ArithValue::I16(lhs), ArithValue::I16(rhs)) => lhs == rhs,
            (ArithValue::I32(lhs), ArithValue::I32(rhs)) => lhs == rhs,
            (ArithValue::I64(lhs), ArithValue::I64(rhs)) => lhs == rhs,
            (ArithValue::I128(lhs), ArithValue::I128(rhs)) => lhs == rhs,
            (ArithValue::U8(lhs), ArithValue::U8(rhs)) => lhs == rhs,
            (ArithValue::U16(lhs), ArithValue::U16(rhs)) => lhs == rhs,
            (ArithValue::U32(lhs), ArithValue::U32(rhs)) => lhs == rhs,
            (ArithValue::U64(lhs), ArithValue::U64(rhs)) => lhs == rhs,
            (ArithValue::U128(lhs), ArithValue::U128(rhs)) => lhs == rhs,
            (ArithValue::F32(lhs), ArithValue::F32(rhs)) => lhs.to_bits() == rhs.to_bits(),
            (ArithValue::F64(lhs), ArithValue::F64(rhs)) => lhs.to_bits() == rhs.to_bits(),
            _ => false,
        }
    }
}

impl Eq for ArithValue {}

impl Hash for ArithValue {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            ArithValue::I8(value) => {
                0_u8.hash(state);
                value.hash(state);
            }
            ArithValue::I16(value) => {
                1_u8.hash(state);
                value.hash(state);
            }
            ArithValue::I32(value) => {
                2_u8.hash(state);
                value.hash(state);
            }
            ArithValue::I64(value) => {
                3_u8.hash(state);
                value.hash(state);
            }
            ArithValue::I128(value) => {
                4_u8.hash(state);
                value.hash(state);
            }
            ArithValue::U8(value) => {
                5_u8.hash(state);
                value.hash(state);
            }
            ArithValue::U16(value) => {
                6_u8.hash(state);
                value.hash(state);
            }
            ArithValue::U32(value) => {
                7_u8.hash(state);
                value.hash(state);
            }
            ArithValue::U64(value) => {
                8_u8.hash(state);
                value.hash(state);
            }
            ArithValue::U128(value) => {
                9_u8.hash(state);
                value.hash(state);
            }
            ArithValue::F32(value) => {
                10_u8.hash(state);
                value.to_bits().hash(state);
            }
            ArithValue::F64(value) => {
                11_u8.hash(state);
                value.to_bits().hash(state);
            }
        }
    }
}

impl Display for ArithValue {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            ArithValue::I8(value) => write!(f, "{value}"),
            ArithValue::I16(value) => write!(f, "{value}"),
            ArithValue::I32(value) => write!(f, "{value}"),
            ArithValue::I64(value) => write!(f, "{value}"),
            ArithValue::I128(value) => write!(f, "{value}"),
            ArithValue::U8(value) => write!(f, "{value}"),
            ArithValue::U16(value) => write!(f, "{value}"),
            ArithValue::U32(value) => write!(f, "{value}"),
            ArithValue::U64(value) => write!(f, "{value}"),
            ArithValue::U128(value) => write!(f, "{value}"),
            ArithValue::F32(value) => {
                if value.fract() == 0.0 {
                    write!(f, "{value:.1}")
                } else {
                    write!(f, "{value}")
                }
            }
            ArithValue::F64(value) => {
                if value.fract() == 0.0 {
                    write!(f, "{value:.1}")
                } else {
                    write!(f, "{value}")
                }
            }
        }
    }
}

/// Error returned when an [`ArithValue`] cannot be converted losslessly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArithConversionError {
    /// A human-readable description of the value that could not be converted.
    pub value: String,
}

impl std::fmt::Display for ArithConversionError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ArithValue cannot be converted losslessly: {}",
            self.value
        )
    }
}

impl std::error::Error for ArithConversionError {}

impl From<i64> for ArithValue {
    fn from(value: i64) -> Self {
        ArithValue::I64(value)
    }
}

impl TryFrom<ArithValue> for i64 {
    type Error = ArithConversionError;

    fn try_from(v: ArithValue) -> Result<Self, Self::Error> {
        match v {
            // Infallible widening conversions.
            ArithValue::I8(x) => Ok(x as i64),
            ArithValue::I16(x) => Ok(x as i64),
            ArithValue::I32(x) => Ok(x as i64),
            ArithValue::I64(x) => Ok(x),
            // Narrowing / potentially lossy conversions.
            ArithValue::I128(x) => i64::try_from(x).map_err(|_| ArithConversionError {
                value: format!("I128({x})"),
            }),
            // Unsigned widening (infallible for u8..u32).
            ArithValue::U8(x) => Ok(x as i64),
            ArithValue::U16(x) => Ok(x as i64),
            ArithValue::U32(x) => Ok(x as i64),
            // u64 > i64::MAX wraps to negative with `as i64`.
            ArithValue::U64(x) => i64::try_from(x).map_err(|_| ArithConversionError {
                value: format!("U64({x})"),
            }),
            ArithValue::U128(x) => i64::try_from(x).map_err(|_| ArithConversionError {
                value: format!("U128({x})"),
            }),
            // Float-to-int: reject values outside i64 range or non-finite.
            ArithValue::F32(x) => float_to_i64(x as f64, &format!("F32({x})")),
            ArithValue::F64(x) => float_to_i64(x, &format!("F64({x})")),
        }
    }
}

/// Convert a float to i64, rejecting values that are out of range, non-finite,
/// or have a fractional part.
fn float_to_i64(x: f64, label: &str) -> Result<i64, ArithConversionError> {
    // i64::MAX rounds up to 2^63 as f64, so the upper bound is exclusive.
    const LIMIT: f64 = -(i64::MIN as f64);
    if !x.is_finite() || x.fract() != 0.0 || !(-LIMIT..LIMIT).contains(&x) {
        Err(ArithConversionError {
            value: label.to_string(),
        })
    } else {
        Ok(x as i64)
    }
}

impl ArithValue {
    /// Lossy conversion to `i64`, matching the old `From<ArithValue> for i64` semantics.
    ///
    /// Prefer [`TryFrom`] for new code. This method exists for call sites that
    /// intentionally accept truncation or wrapping (e.g. abstract interpretation
    /// where out-of-range values are widened to `Top` anyway).
    pub fn to_i64_lossy(&self) -> i64 {
        match *self {
            ArithValue::I8(x) => x as i64,
            ArithValue::I16(x) => x as i64,
            ArithValue::I32(x) => x as i64,
            ArithValue::I64(x) => x,
            ArithValue::I128(x) => x as i64,
            ArithValue::U8(x) => x as i64,
            ArithValue::U16(x) => x as i64,
            ArithValue::U32(x) => x as i64,
            ArithValue::U64(x) => x as i64,
            ArithValue::U128(x) => x as i64,
            ArithValue::F32(x) => x as i64,
            ArithValue::F64(x) => x as i64,
        }
    }
}

impl Typeof<ArithType> for ArithValue {
    fn type_of(&self) -> ArithType {
        match self {
            ArithValue::I8(_) => ArithType::I8,
            ArithValue::I16(_) => ArithType::I16,
            ArithValue::I32(_) => ArithType::I32,
            ArithValue::I64(_) => ArithType::I64,
            ArithValue::I128(_) => ArithType::I128,
            ArithValue::U8(_) => ArithType::U8,
            ArithValue::U16(_) => ArithType::U16,
            ArithValue::U32(_) => ArithType::U32,
            ArithValue::U64(_) => ArithType::U64,
            ArithValue::U128(_) => ArithType::U128,
            ArithValue::F32(_) => ArithType::F32,
            ArithValue::F64(_) => ArithType::F64,
        }
    }

    /// Read a parsed literal under a numeric annotation.
    ///
    /// Integer literals parse as `I64` and float literals as `F64`, so an
    /// annotation selects the width: `constant 1 -> i32` stores `I32(1)`. An
    /// integer converts to any integer type that holds it exactly; a float
    /// rounds to `f32` unless it overflows. Integers and floats never convert
    /// into each other.
    fn resolve_annotation(self, annotation: &ArithType) -> Result<Self, Self> {
        if self.type_of() == *annotation {
            return Ok(self);
        }
        let resolved = match self {
            ArithValue::I64(value) => match annotation {
                ArithType::I8 => i8::try_from(value).ok().map(ArithValue::I8),
                ArithType::I16 => i16::try_from(value).ok().map(ArithValue::I16),
                ArithType::I32 => i32::try_from(value).ok().map(ArithValue::I32),
                ArithType::I128 => Some(ArithValue::I128(value.into())),
                ArithType::U8 => u8::try_from(value).ok().map(ArithValue::U8),
                ArithType::U16 => u16::try_from(value).ok().map(ArithValue::U16),
                ArithType::U32 => u32::try_from(value).ok().map(ArithValue::U32),
                ArithType::U64 => u64::try_from(value).ok().map(ArithValue::U64),
                ArithType::U128 => u128::try_from(value).ok().map(ArithValue::U128),
                _ => None,
            },
            ArithValue::F64(value) if *annotation == ArithType::F32 => {
                let narrowed = value as f32;
                (narrowed.is_finite() || !value.is_finite()).then_some(ArithValue::F32(narrowed))
            }
            _ => None,
        };
        resolved.ok_or(self)
    }
}

impl DirectlyParsable for ArithValue {}

impl<'t> HasParser<'t> for ArithValue {
    type Output = ArithValue;

    fn parser<I>() -> BoxedParser<'t, I, Self::Output>
    where
        I: TokenInput<'t>,
    {
        let integer =
            select! { Token::Int(value) = e => (value, e.span()) }.try_map(|(value, span), _| {
                value.parse::<i64>().map(ArithValue::I64).map_err(|_| {
                    Rich::custom(span, format!("invalid i64 literal for ArithValue: {value}"))
                })
            });

        let float =
            select! { Token::Float(value) = e => (value, e.span()) }.try_map(|(value, span), _| {
                value.parse::<f64>().map(ArithValue::F64).map_err(|_| {
                    Rich::custom(span, format!("invalid f64 literal for ArithValue: {value}"))
                })
            });

        float.or(integer).labelled("arith value").boxed()
    }
}

impl PrettyPrint for ArithValue {
    fn namespaced_pretty_print<'a, L: Dialect + PrettyPrint>(
        &self,
        doc: &'a Document<'a, L>,
        _namespace: &[&str],
    ) -> ArenaDoc<'a>
    where
        L::Type: std::fmt::Display,
    {
        doc.text(self.to_string())
    }
}
