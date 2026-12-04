use kirin::prelude::{CompileTimeValue, PrettyPrint};
use kirin_interpreter::dialect::{ForwardEval, Interpretable, SparseForwardInterp};

use crate::Array;

/// Forward array execution supplied by the interpreter's value domain.
pub trait ArrayEval<I, T>: Sized
where
    I: SparseForwardInterp<Value = Self>,
    T: CompileTimeValue + PrettyPrint,
{
    fn eval_array(op: &Array<T>, interp: &mut I) -> Result<I::Effect, I::Error>;
}

impl<I, T> Interpretable<I, ForwardEval> for Array<T>
where
    I: SparseForwardInterp,
    I::Value: ArrayEval<I, T>,
    T: CompileTimeValue + PrettyPrint,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        I::Value::eval_array(self, interp)
    }
}
