//! Errors from checking terms and building statement signatures.

use kirin_ir::{Function, Symbol};
use thiserror::Error;

use crate::{BaseSort, Sort, StaticTermId};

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
}

/// A static term that has no sort. `term` is where the error was found;
/// `shown` renders it for the message.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum SortError<B> {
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
    #[error("`{shown}` has sort `{found}`, but `{expected}` was expected")]
    SortMismatch {
        term: StaticTermId,
        shown: String,
        expected: Sort<B>,
        found: Sort<B>,
    },
    #[error(
        "a signature's argument or result contains `{shown}`, which is quantified, guarded or \
         asserting; move that into the signature's own quantifiers, guards, existentials or asserts"
    )]
    NotPrenex { term: StaticTermId, shown: String },
    #[error(
        "`{shown}` evaluates to a value of sort `{found}`, but its signature's result is `{expected}`"
    )]
    EvalSort {
        term: StaticTermId,
        shown: String,
        expected: BaseSort<B>,
        found: BaseSort<B>,
    },
}

/// An annotation that is not a well-sorted type, from
/// [`Statics::term_from_expr`](crate::Statics::term_from_expr). `shown` names the offending
/// part of the annotation.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum TypeExprError<B> {
    #[error("`{shown}` has sort `{found}`, but `{expected}` was expected")]
    SortMismatch {
        shown: String,
        expected: Sort<B>,
        found: Sort<B>,
    },
    #[error("{shown} expects {expected} arguments, but got {found}")]
    ArityMismatch {
        shown: String,
        expected: usize,
        found: usize,
    },
    #[error("{shown} is where `{expected}` was expected, which is not a list sort")]
    UnexpectedList { shown: String, expected: Sort<B> },
    #[error("the type is a placeholder, not yet known")]
    Placeholder,
}
