use kirin::prelude::{CompileTimeValue, PrettyPrint};
use kirin_interpreter::dialect::{ForwardEval, Interpretable, SparseForwardInterp};

use crate::{Array, ArrayRefOps};

/// Forward execution of array value operations, supplied by the interpreter's
/// value domain.
pub trait ArrayEval<I, T>: Sized
where
    I: SparseForwardInterp<Value = Self>,
    T: CompileTimeValue + PrettyPrint,
{
    fn eval_array(op: &Array<T>, interp: &mut I) -> Result<I::Effect, I::Error>;
}

/// Forward execution of array reference operations. A value domain implements
/// this separately from [`ArrayEval`], and only if it models reference identity.
pub trait ArrayRefEval<I, T>: Sized
where
    I: SparseForwardInterp<Value = Self>,
    T: CompileTimeValue + PrettyPrint,
{
    fn eval_array_ref(op: &ArrayRefOps<T>, interp: &mut I) -> Result<I::Effect, I::Error>;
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

impl<I, T> Interpretable<I, ForwardEval> for ArrayRefOps<T>
where
    I: SparseForwardInterp,
    I::Value: ArrayRefEval<I, T>,
    T: CompileTimeValue + PrettyPrint,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        I::Value::eval_array_ref(self, interp)
    }
}
