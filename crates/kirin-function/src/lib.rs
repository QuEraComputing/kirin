//! Function dialect for Kirin.
//!
//! This dialect provides operations for defining, calling, and returning from
//! functions. It supports two composition styles:
//!
//! - **[`Lexical`]**: Inline lambdas with captures. Functions are defined
//!   lexically inside a parent scope and can capture SSA values from that
//!   scope. Suited for source-level representations.
//!
//! - **[`Lifted`]**: Top-level function bindings. Lambdas are "lifted" to
//!   standalone functions and references are created via `bind`. Suited for
//!   lowered representations closer to a call graph.
//!
//! Both enums share `Function`, `Call`, and `Return` — they differ only
//! in how functions are *introduced* (inline `Lambda` vs top-level `Bind`).

use kirin::prelude::*;
use kirin_interpreter::Interpretable;
use kirin_wildcard::RewriteDialect;

pub mod bind;
pub mod call;
pub mod function;
pub mod lambda;
pub mod ret;

pub use bind::Bind;
pub use call::{Call, CallFunction, CallLike, CallNamed, CallSpecialized, CallStaged};
pub use function::Function;
pub use lambda::Lambda;
pub use ret::Return;

pub mod interpreter;

#[cfg(test)]
mod tests;

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    Dialect,
    RewriteDialect,
    HasParser,
    PrettyPrint,
    Interpretable,
)]
#[wraps]
#[kirin(builders, type = T)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Lexical<T: CompileTimeValue> {
    Function(Function<T>),
    Call(Call<T>),
    Lambda(Lambda<T>),
    Return(Return<T>),
}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    Dialect,
    RewriteDialect,
    HasParser,
    PrettyPrint,
    Interpretable,
)]
#[wraps]
#[kirin(builders, type = T)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Lifted<T: CompileTimeValue> {
    Function(Function<T>),
    Call(Call<T>),
    Bind(Bind<T>),
    Return(Return<T>),
}
