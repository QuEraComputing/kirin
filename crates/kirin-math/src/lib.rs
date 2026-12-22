//! Scalar math operations and floating-point constants.
//!
//! Wrap `Math<T>` in a language with IR type `T`. With the default `libm`
//! feature, the primitive `f32` and `f64` types implement [`MathValue`]; their
//! predicates return `bool`, which the interpreter stores as `0.0` for false and
//! `1.0` for true. Disable default features to drop `libm` when the language
//! uses its own value type.
//!
//! ```
//! # #[cfg(feature = "libm")] {
//! use kirin_math::MathValue;
//!
//! let root = MathValue::sqrt(-1.0_f64).unwrap();
//! assert_eq!(root.isnan(), Some(true));
//! # }
//! ```

pub mod interpreter;
mod value;

use kirin::prelude::*;
pub use value::MathValue;

pub mod constants {
    pub mod f32 {
        pub use std::f32::consts::{E, PI, TAU};
    }

    pub mod f64 {
        pub use std::f64::consts::{E, PI, TAU};
    }
}

/// Scalar math operations over the language's value type.
///
/// Every operation is pure, so an unused result can be discarded. None is
/// speculatable: an operation fails with
/// [`MathTypeMismatch`](interpreter::MathTypeMismatch) when the value type does
/// not support it, so it must not be hoisted to where it would run on a path
/// that did not run it before.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint)]
#[non_exhaustive]
#[kirin(pure, builders, type = T)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Math<T: CompileTimeValue> {
    #[chumsky(format = "$sin {x} -> {result:type}")]
    Sin { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$cos {x} -> {result:type}")]
    Cos { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$tan {x} -> {result:type}")]
    Tan { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$asin {x} -> {result:type}")]
    Asin { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$acos {x} -> {result:type}")]
    Acos { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$atan {x} -> {result:type}")]
    Atan { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$atan2 {y}, {x} -> {result:type}")]
    Atan2 {
        y: SSAValue,
        x: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$sinh {x} -> {result:type}")]
    Sinh { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$cosh {x} -> {result:type}")]
    Cosh { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$tanh {x} -> {result:type}")]
    Tanh { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$asinh {x} -> {result:type}")]
    Asinh { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$atanh {x} -> {result:type}")]
    Atanh { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$exp {x} -> {result:type}")]
    Exp { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$expm1 {x} -> {result:type}")]
    Expm1 { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$log {x}, {base} -> {result:type}")]
    Log {
        x: SSAValue,
        base: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$log10 {x} -> {result:type}")]
    Log10 { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$log2 {x} -> {result:type}")]
    Log2 { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$log1p {x} -> {result:type}")]
    Log1p { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$pow {x}, {y} -> {result:type}")]
    Pow {
        x: SSAValue,
        y: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$sqrt {x} -> {result:type}")]
    Sqrt { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$ceil {x} -> {result:type}")]
    Ceil { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$floor {x} -> {result:type}")]
    Floor { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$trunc {x} -> {result:type}")]
    Trunc { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$fabs {x} -> {result:type}")]
    Fabs { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$copysign {x}, {y} -> {result:type}")]
    Copysign {
        x: SSAValue,
        y: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$fmod {x}, {y} -> {result:type}")]
    Fmod {
        x: SSAValue,
        y: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$remainder {x}, {y} -> {result:type}")]
    Remainder {
        x: SSAValue,
        y: SSAValue,
        result: ResultValue,
    },
    #[chumsky(format = "$erf {x} -> {result:type}")]
    Erf { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$erfc {x} -> {result:type}")]
    Erfc { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$gamma {x} -> {result:type}")]
    Gamma { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$lgamma {x} -> {result:type}")]
    Lgamma { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$degrees {x} -> {result:type}")]
    Degrees { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$radians {x} -> {result:type}")]
    Radians { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$isfinite {x} -> {result:type}")]
    Isfinite { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$isinf {x} -> {result:type}")]
    Isinf { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$isnan {x} -> {result:type}")]
    Isnan { x: SSAValue, result: ResultValue },
    #[chumsky(format = "$ulp {x} -> {result:type}")]
    Ulp { x: SSAValue, result: ResultValue },
    #[doc(hidden)]
    __Phantom(std::marker::PhantomData<T>),
}
