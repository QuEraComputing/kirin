use kirin_arith::ArithType;
use kirin_function::{Bind, Call, Return};
use kirin_ir::{CFG, Dialect, Signature};
use kirin_wildcard::RewriteDialect;

/// Test language: Function + Bind + Call + Return.
/// Used for function call/bind roundtrip tests.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, RewriteDialect)]
#[cfg_attr(feature = "parser", derive(kirin_chumsky::HasParser))]
#[cfg_attr(feature = "pretty", derive(kirin_derive_chumsky::PrettyPrint))]
#[kirin(builders, type = ArithType, crate = kirin_ir)]
#[cfg_attr(feature = "parser", chumsky(crate = kirin_chumsky))]
#[cfg_attr(feature = "pretty", pretty(crate = kirin_prettyless))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CallableLanguage {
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
    Call(Call<ArithType>),
    #[wraps]
    Bind(Bind<ArithType>),
    #[wraps]
    Return(Return<ArithType>),
}
