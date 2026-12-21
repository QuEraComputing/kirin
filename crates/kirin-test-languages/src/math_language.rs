use kirin_arith::{Arith, ArithType, ArithValue};
use kirin_chumsky::HasParser;
use kirin_constant::Constant;
use kirin_derive_chumsky::PrettyPrint;
use kirin_function::{Function, Return};
use kirin_interpreter::Interpretable;
use kirin_ir::Dialect;
use kirin_math::Math;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint, Interpretable)]
#[wraps]
#[kirin(type = ArithType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
pub enum MathLanguage {
    Function(Function<ArithType>),
    Constant(Constant<ArithValue, ArithType>),
    Arith(Arith<ArithType>),
    Math(Math<ArithType>),
    Return(Return<ArithType>),
}
