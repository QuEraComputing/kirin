use kirin::prelude::{CompileTimeValue, HasBottom};
use kirin_interpreter::dialect::{
    ClassicLiveness, ClassicLivenessInterp, DemandInterp, ForwardEval, Interpretable,
    InterpreterError, SparseForwardEffect, SparseForwardInterp, StrongDemand,
};
use thiserror::Error;

use crate::{Math, MathValue};

impl<I, T> Interpretable<I, ClassicLiveness> for Math<T>
where
    I: ClassicLivenessInterp,
    T: CompileTimeValue,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.gen_uses_kill_defs(self)
    }
}

impl<I, T> Interpretable<I, StrongDemand> for Math<T>
where
    I: DemandInterp,
    I::Value: HasBottom + PartialEq,
    T: CompileTimeValue,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.demand_uses_if_observable(self)
    }
}

impl<I, T> Interpretable<I, ForwardEval> for Math<T>
where
    I: SparseForwardInterp,
    I::Value: MathValue,
    <I::Value as MathValue>::Bool: Into<I::Value>,
    I::Error: From<MathTypeMismatch>,
    T: CompileTimeValue,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        let (result, value) = match self {
            Math::Sin { x, result } => (*result, interp.read(*x)?.sin()),
            Math::Cos { x, result } => (*result, interp.read(*x)?.cos()),
            Math::Tan { x, result } => (*result, interp.read(*x)?.tan()),
            Math::Asin { x, result } => (*result, interp.read(*x)?.asin()),
            Math::Acos { x, result } => (*result, interp.read(*x)?.acos()),
            Math::Atan { x, result } => (*result, interp.read(*x)?.atan()),
            Math::Atan2 { y, x, result } => (*result, interp.read(*y)?.atan2(interp.read(*x)?)),
            Math::Sinh { x, result } => (*result, interp.read(*x)?.sinh()),
            Math::Cosh { x, result } => (*result, interp.read(*x)?.cosh()),
            Math::Tanh { x, result } => (*result, interp.read(*x)?.tanh()),
            Math::Asinh { x, result } => (*result, interp.read(*x)?.asinh()),
            Math::Atanh { x, result } => (*result, interp.read(*x)?.atanh()),
            Math::Exp { x, result } => (*result, interp.read(*x)?.exp()),
            Math::Expm1 { x, result } => (*result, interp.read(*x)?.expm1()),
            Math::Log { x, base, result } => (*result, interp.read(*x)?.log(interp.read(*base)?)),
            Math::Log10 { x, result } => (*result, interp.read(*x)?.log10()),
            Math::Log2 { x, result } => (*result, interp.read(*x)?.log2()),
            Math::Log1p { x, result } => (*result, interp.read(*x)?.log1p()),
            Math::Pow { x, y, result } => (*result, interp.read(*x)?.pow(interp.read(*y)?)),
            Math::Sqrt { x, result } => (*result, interp.read(*x)?.sqrt()),
            Math::Ceil { x, result } => (*result, interp.read(*x)?.ceil()),
            Math::Floor { x, result } => (*result, interp.read(*x)?.floor()),
            Math::Trunc { x, result } => (*result, interp.read(*x)?.trunc()),
            Math::Fabs { x, result } => (*result, interp.read(*x)?.fabs()),
            Math::Copysign { x, y, result } => {
                (*result, interp.read(*x)?.copysign(interp.read(*y)?))
            }
            Math::Fmod { x, y, result } => (*result, interp.read(*x)?.fmod(interp.read(*y)?)),
            Math::Remainder { x, y, result } => {
                (*result, interp.read(*x)?.remainder(interp.read(*y)?))
            }
            Math::Erf { x, result } => (*result, interp.read(*x)?.erf()),
            Math::Erfc { x, result } => (*result, interp.read(*x)?.erfc()),
            Math::Gamma { x, result } => (*result, interp.read(*x)?.gamma()),
            Math::Lgamma { x, result } => (*result, interp.read(*x)?.lgamma()),
            Math::Degrees { x, result } => (*result, interp.read(*x)?.degrees()),
            Math::Radians { x, result } => (*result, interp.read(*x)?.radians()),
            Math::Isfinite { x, result } => (*result, interp.read(*x)?.isfinite().map(Into::into)),
            Math::Isinf { x, result } => (*result, interp.read(*x)?.isinf().map(Into::into)),
            Math::Isnan { x, result } => (*result, interp.read(*x)?.isnan().map(Into::into)),
            Math::Ulp { x, result } => (*result, interp.read(*x)?.ulp()),
            Math::__Phantom(..) => unreachable!(),
        };
        interp.write(result, value.ok_or(MathTypeMismatch)?)?;
        Ok(SparseForwardEffect::Next)
    }
}

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
#[error("invalid math operand types")]
pub struct MathTypeMismatch;

impl From<MathTypeMismatch> for InterpreterError {
    fn from(_: MathTypeMismatch) -> Self {
        Self::Custom("invalid math operand types")
    }
}
