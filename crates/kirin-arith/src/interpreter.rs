use std::ops::{Add, Mul, Neg, Sub};

use kirin::prelude::{CompileTimeValue, HasBottom};
use kirin_interpreter::dialect::{
    ClassicLiveness, ClassicLivenessInterp, DemandInterp, ForwardEval, Interpretable,
    InterpreterError, SparseForwardEffect, SparseForwardInterp, StrongDemand,
};
use thiserror::Error;

use crate::{Arith, ArithConversionError, CheckedDiv, CheckedRem};

/// Classic (weak) per-point liveness: kill the result, gen all operands.
impl<I, T> Interpretable<I, ClassicLiveness> for Arith<T>
where
    I: ClassicLivenessInterp,
    T: CompileTimeValue,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.gen_uses_kill_defs(self)
    }
}

/// Backward demand: purity-aware neededness. `Arith` is `#[kirin(pure)]`, so
/// operands are demanded only when a result is demanded.
impl<I, T> Interpretable<I, StrongDemand> for Arith<T>
where
    I: DemandInterp,
    I::Value: HasBottom + PartialEq,
    T: CompileTimeValue,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.demand_uses_if_observable(self)
    }
}

impl<I, T> Interpretable<I, ForwardEval> for Arith<T>
where
    I: SparseForwardInterp,
    I::Value: Add<Output = I::Value>
        + Sub<Output = I::Value>
        + Mul<Output = I::Value>
        + Neg<Output = I::Value>
        + CheckedDiv
        + CheckedRem,
    I::Error: From<DivisionByZero>,
    T: CompileTimeValue,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        match self {
            Arith::Add {
                lhs, rhs, result, ..
            } => {
                let value = interp.read(*lhs)? + interp.read(*rhs)?;
                interp.write(*result, value)?;
            }
            Arith::Sub {
                lhs, rhs, result, ..
            } => {
                let value = interp.read(*lhs)? - interp.read(*rhs)?;
                interp.write(*result, value)?;
            }
            Arith::Mul {
                lhs, rhs, result, ..
            } => {
                let value = interp.read(*lhs)? * interp.read(*rhs)?;
                interp.write(*result, value)?;
            }
            Arith::Div {
                lhs, rhs, result, ..
            } => {
                let Some(value) = interp.read(*lhs)?.checked_div(interp.read(*rhs)?) else {
                    return Ok(SparseForwardEffect::Trap(DivisionByZero.into()));
                };
                interp.write(*result, value)?;
            }
            Arith::Rem {
                lhs, rhs, result, ..
            } => {
                let Some(value) = interp.read(*lhs)?.checked_rem(interp.read(*rhs)?) else {
                    return Ok(SparseForwardEffect::Trap(DivisionByZero.into()));
                };
                interp.write(*result, value)?;
            }
            Arith::Neg {
                operand, result, ..
            } => {
                let value = -interp.read(*operand)?;
                interp.write(*result, value)?;
            }
            Arith::__Phantom(..) => unreachable!(),
        }
        Ok(SparseForwardEffect::Next)
    }
}

#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
#[error("division by zero")]
pub struct DivisionByZero;

impl From<DivisionByZero> for InterpreterError {
    fn from(_: DivisionByZero) -> Self {
        Self::Custom("division by zero")
    }
}

impl From<ArithConversionError> for InterpreterError {
    fn from(_: ArithConversionError) -> Self {
        Self::Custom("ArithValue cannot be converted losslessly")
    }
}
