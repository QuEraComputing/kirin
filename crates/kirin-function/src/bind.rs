use kirin::prelude::*;
use kirin_wildcard::RewriteDialect;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, RewriteDialect, HasParser, PrettyPrint)]
#[kirin(builders, type = T)]
#[chumsky(format = "$bind {target} captures({captures}) -> {res:type}")]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Bind<T: CompileTimeValue> {
    target: Symbol,
    captures: Vec<SSAValue>,
    res: ResultValue,
    #[kirin(default)]
    marker: std::marker::PhantomData<T>,
}
