//! Errors from checking terms and building statement signatures.

use kirin_ir::{Function, Symbol};
use thiserror::Error;

use crate::{BaseKind, Kind, StaticTermId};

/// A statement whose signature cannot be built yet, from
/// [`HasTypeSig::type_sig`](crate::HasTypeSig::type_sig). Only calls fail:
/// a call's signature is its callee's, which must be known.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum SigError {
    /// The callee's signature has not been inferred yet. Inference infers
    /// it and builds the caller's signature again.
    #[error("the signature of function {0:?} is not known")]
    MissingCallee(Function),
    /// The callee's name does not resolve to a function.
    #[error("symbol {0:?} does not name a function")]
    UnresolvedSymbol(Symbol),
    /// The callee is one staged or specialized version of a function, but
    /// signatures are inferred per function.
    #[error("a call of a staged or specialized function has no signature yet")]
    UnsupportedCallee,
}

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
    #[error("`{shown}` has kind `{found}`, but `{expected}` was expected")]
    KindMismatch {
        term: StaticTermId,
        shown: String,
        expected: Kind<B>,
        found: Kind<B>,
    },
    #[error(
        "`{shown}` is quantified, guarded or asserting, so it cannot occur in a signature's \
         arguments, results or static arguments; a signature states these in its own \
         quantifiers, guards, existentials and asserts"
    )]
    NotPrenex { term: StaticTermId, shown: String },
    #[error("implicit quantifier {quantifier} does not exist: there are only {count} quantifiers")]
    UnknownQuantifier { quantifier: usize, count: usize },
    #[error(
        "`{shown}` evaluates to a value of kind `{found}`, but its signature's result is `{expected}`"
    )]
    EvalKind {
        term: StaticTermId,
        shown: String,
        expected: BaseKind<B>,
        found: BaseKind<B>,
    },
}
