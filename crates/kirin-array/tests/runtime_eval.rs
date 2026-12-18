//! A non-CPU value domain keeps its own generic `ArrayEval` impl while the
//! default `cpu` feature, and with it the CPU evaluator, is enabled.

use kirin::prelude::{CompileTimeValue, PrettyPrint};
use kirin_array::{Array, interpreter::ArrayEval};
use kirin_interpreter::dialect::{SparseForwardEffect, SparseForwardInterp};

struct RuntimeValue;

impl<I, T> ArrayEval<I, T> for RuntimeValue
where
    I: SparseForwardInterp<Value = Self>,
    T: CompileTimeValue + PrettyPrint,
{
    fn eval_array(_op: &Array<T>, _interp: &mut I) -> Result<I::Effect, I::Error> {
        Ok(SparseForwardEffect::Next)
    }
}

/// The regression is the impl above compiling under default features. It relies
/// on `ArrayTypedValue<E>: ArrayValue`; without that supertrait the CPU
/// evaluator's blanket impl would overlap it (E0119).
#[test]
fn runtime_value_domain_supplies_its_own_array_eval() {
    let _ = RuntimeValue;
}
