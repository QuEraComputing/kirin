pub mod interpreter;

use kirin::prelude::*;
use kirin_wildcard::RewriteDialect;

#[cfg(test)]
mod tests;

#[derive(HasParser, PrettyPrint)]
#[chumsky(format = "$constant {value} -> {result:type}")]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, RewriteDialect)]
#[kirin(constant, pure, builders = new, type = Ty)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Constant<T: CompileTimeValue + Typeof<Ty> + PrettyPrint, Ty: CompileTimeValue> {
    #[kirin(into)]
    pub value: T,
    #[kirin(type = value.type_of())]
    pub result: ResultValue,
    #[kirin(default)]
    pub marker: std::marker::PhantomData<Ty>,
}
