use kirin_chumsky::HasParser;
use kirin_derive_chumsky::PrettyPrint;
use kirin_function::{Function, Return};
use kirin_interpreter::Interpretable;
use kirin_ir::Dialect;
use kirin_math::Math;
use kirin_test_types::SimpleType;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, HasParser, PrettyPrint, Interpretable)]
#[wraps]
#[kirin(type = SimpleType, crate = kirin_ir)]
#[chumsky(crate = kirin_chumsky)]
#[pretty(crate = kirin_prettyless)]
pub enum MathLanguage {
    Function(Function<SimpleType>),
    Math(Math<SimpleType>),
    Return(Return<SimpleType>),
}
