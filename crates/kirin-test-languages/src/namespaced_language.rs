use kirin_arith::{Arith, ArithType};
use kirin_cf::ControlFlow;
use kirin_function::Return;
use kirin_ir::{CFG, Dialect, Signature};
use kirin_wildcard::RewriteDialect;

/// Test language with namespace prefixes on wraps variants.
/// Arith ops become `arith.add`, ControlFlow becomes `cf.br`, Return becomes `func.ret`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, RewriteDialect)]
#[cfg_attr(feature = "parser", derive(kirin_chumsky::HasParser))]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[kirin(builders, type = ArithType, crate = kirin_ir)]
#[cfg_attr(feature = "parser", chumsky(crate = kirin_chumsky))]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum NamespacedLanguage {
    #[cfg_attr(
        any(feature = "parser", feature = "pretty"),
        chumsky(format = "fn {:name}{sig} {body}")
    )]
    Function {
        #[kirin(callable_body)]
        body: CFG,
        sig: Signature<ArithType>,
    },
    #[wraps]
    #[cfg_attr(any(feature = "parser", feature = "pretty"), chumsky(format = "arith"))]
    Arith(Arith<ArithType>),
    #[wraps]
    #[cfg_attr(any(feature = "parser", feature = "pretty"), chumsky(format = "cf"))]
    ControlFlow(ControlFlow<ArithType>),
    #[wraps]
    #[cfg_attr(any(feature = "parser", feature = "pretty"), chumsky(format = "func"))]
    Return(Return<ArithType>),
}
