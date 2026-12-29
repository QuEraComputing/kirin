use kirin_array::{Array, interpreter::ArrayEval};
use kirin_interpreter::AbstractInterpreter;
use kirin_interpreter::dialect::SparseForwardInterp;
use kirin_ir::CompileTimeValue;
use kirin_prettyless::PrettyPrint;

use super::ConstPropValue;

/// Array contents are not tracked: every result is `Top`, or `Bottom` if an
/// operand is. `ArrayRefEval` is not implemented, since a lattice value does
/// not model the identity of a reference.
impl<I, T, C, S, F> ArrayEval<I, T> for ConstPropValue<C, S, F>
where
    I: SparseForwardInterp<Value = Self> + AbstractInterpreter,
    T: CompileTimeValue + PrettyPrint,
    C: Clone + PartialEq,
    S: Clone + PartialEq,
    F: Clone + PartialEq,
{
    fn eval_array(op: &Array<T>, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.conservative_fallback(op)
    }
}
