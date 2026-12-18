//! Errors from checking terms.

use thiserror::Error;

use crate::{Kind, StaticTermId};

/// A static term that has no kind. `term` is where the error was found;
/// `shown` renders it for the message.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum KindError<B> {
    #[error("bound variable {index} has no binder: it is under only {depth} binders")]
    UnboundVar {
        term: StaticTermId,
        index: usize,
        depth: usize,
    },
    #[error("`{shown}` expects {expected} arguments, but got {found}")]
    ArityMismatch {
        term: StaticTermId,
        shown: String,
        expected: usize,
        found: usize,
    },
    #[error("a product needs at least 2 components, but `{shown}` has {found}")]
    ShortProduct {
        term: StaticTermId,
        shown: String,
        found: usize,
    },
    #[error("`{shown}` has kind `{found}`, but `{expected}` was expected")]
    KindMismatch {
        term: StaticTermId,
        shown: String,
        expected: Kind<B>,
        found: Kind<B>,
    },
    #[error(
        "`{shown}` evaluates to a value of kind `{found}`, but its signature's result is `{expected}`"
    )]
    EvalKind {
        term: StaticTermId,
        shown: String,
        expected: Kind<B>,
        found: Kind<B>,
    },
}
