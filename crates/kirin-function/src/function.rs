use kirin::prelude::*;
use kirin_wildcard::RewriteDialect;

/// Structural function-definition statement used by function text parsing.
///
/// The `sig` field stores the function's type signature (`(T, T) -> T`),
/// parsed from the format string. `derive(Dialect)` generates `HasSignature`
/// which returns `Some(self.sig.clone())`.
#[derive(Clone, Hash, PartialEq, Eq, Debug, Dialect, RewriteDialect, HasParser, PrettyPrint)]
#[kirin(builders, type = T)]
#[chumsky(format = "fn {:name}{sig} {body}")]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Function<T: CompileTimeValue> {
    #[kirin(callable_body)]
    pub(crate) body: CFG,
    pub(crate) sig: Signature<T>,
    #[kirin(default)]
    marker: std::marker::PhantomData<T>,
}
