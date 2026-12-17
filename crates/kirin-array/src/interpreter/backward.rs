use kirin::prelude::{CompileTimeValue, HasBottom, PrettyPrint};
use kirin_interpreter::dialect::{
    ClassicLiveness, ClassicLivenessInterp, DemandInterp, Interpretable, StrongDemand,
};

use crate::{Array, ArrayRefOps};

/// Classic (weak) per-point liveness: kill the results, gen all operands.
impl<I, T> Interpretable<I, ClassicLiveness> for Array<T>
where
    I: ClassicLivenessInterp,
    T: CompileTimeValue + PrettyPrint,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.gen_uses_kill_defs(self)
    }
}

/// Backward demand: purity-aware neededness. Only `rank` is pure. The other
/// operations check runtime indices and shapes or touch a shared reference, so
/// they are roots that demand all of their operands.
impl<I, T> Interpretable<I, StrongDemand> for Array<T>
where
    I: DemandInterp,
    I::Value: HasBottom + PartialEq,
    T: CompileTimeValue + PrettyPrint,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.demand_uses_if_observable(self)
    }
}

impl<I: ClassicLivenessInterp, T: CompileTimeValue + PrettyPrint> Interpretable<I, ClassicLiveness>
    for ArrayRefOps<T>
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.gen_uses_kill_defs(self)
    }
}

impl<I, T> Interpretable<I, StrongDemand> for ArrayRefOps<T>
where
    I: DemandInterp,
    I::Value: HasBottom + PartialEq,
    T: CompileTimeValue + PrettyPrint,
{
    fn interpret(&self, interp: &mut I) -> Result<I::Effect, I::Error> {
        interp.demand_uses_if_observable(self)
    }
}
