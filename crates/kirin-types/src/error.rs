//! Errors from checking terms and building statement signatures.

use kirin_ir::{Block, Function, SSAValue, Statement, Symbol, UniqueLiveSpecializationError};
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
        "a signature's argument or result contains `{shown}`, which is quantified, guarded or \
         asserting; move that into the signature's own quantifiers, guards, existentials or asserts"
    )]
    NotPrenex { term: StaticTermId, shown: String },
    /// A statement signature's quantifier that no argument or result
    /// mentions, and that is not implicit: nothing at a use could determine it.
    #[error("quantifier `a{index}` of `{shown}` occurs in no argument or result")]
    UnusedQuantifier { index: usize, shown: String },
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

/// An annotation that is not a well-kinded type, from
/// [`Statics::term_from_expr`](crate::Statics::term_from_expr). `shown` names the offending
/// part of the annotation.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum TypeExprError<B> {
    #[error("`{shown}` has kind `{found}`, but `{expected}` was expected")]
    KindMismatch {
        shown: String,
        expected: Kind<B>,
        found: Kind<B>,
    },
    #[error("{shown} expects {expected} arguments, but got {found}")]
    ArityMismatch {
        shown: String,
        expected: usize,
        found: usize,
    },
    #[error("{shown} is where `{expected}` was expected, which is not a list kind")]
    UnexpectedList { shown: String, expected: Kind<B> },
    #[error("the type is a placeholder, not yet known")]
    Placeholder,
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum InferError<S> {
    /// Elaboration was given a statement that has no callable body, such as
    /// an `add` instead of a function definition.
    #[error("{statement:?} is not a callable definition")]
    NotCallable { statement: Statement },
    #[error("{statement:?}: {reason}")]
    UnsupportedBody {
        statement: Statement,
        reason: &'static str,
    },
    #[error("{statement:?} has signature `{shown}`: {reason}")]
    UnsupportedSig {
        statement: Statement,
        shown: String,
        reason: &'static str,
    },
    #[error("block {block:?} has no terminator")]
    MissingTerminator { block: Block },
    #[error("{statement:?} has {found} {side} fields, but its signature has {expected} entries")]
    FieldCount {
        statement: Statement,
        side: &'static str,
        expected: usize,
        found: usize,
    },
    #[error("{statement:?}: {side} field {field} cannot take the entry `{entry}`")]
    FieldMismatch {
        statement: Statement,
        side: &'static str,
        field: usize,
        entry: String,
    },
    #[error("{statement:?}: `{left}` does not match `{right}`")]
    Clash {
        statement: Statement,
        left: String,
        right: String,
    },
    #[error("parameter {value:?} has no type annotation")]
    MissingAnnotation { value: SSAValue },
    #[error("the annotation of {value:?} is not a type")]
    Annotation {
        value: SSAValue,
        #[source]
        source: TypeExprError<S>,
    },
    #[error("{statement:?} has an ill-formed signature")]
    IllFormedSig {
        statement: Statement,
        #[source]
        source: KindError<S>,
    },
    #[error("{statement:?} has no signature yet")]
    Signature {
        statement: Statement,
        #[source]
        source: SigError,
    },
    /// The theory showed that a constraint can never hold, e.g. `pred` on
    /// `constant 0` owes `0 ≥ 1`.
    #[error("{statement:?}: `{shown}` can never hold")]
    Unsat { statement: Statement, shown: String },
    /// Nothing binds an index variable that simplification must determine, so no caller
    /// can choose it either.
    #[error("nothing determines `{shown}`, introduced by {statement:?}")]
    Undetermined { statement: Statement, shown: String },
    /// The entry function leaves something open: an unknown, an objective,
    /// or a constraint the theory cannot decide. It has no caller to choose
    /// or discharge it.
    #[error(
        "{statement:?}: `{shown}` is left open, but the entry function has no caller to choose or discharge it"
    )]
    EntryOpen { statement: Statement, shown: String },
    /// An open unknown that nothing uses: its index occurs in no objective
    /// and in the type of no operand of a statement that runs, so no
    /// caller's resolve will be able to set it.
    #[error("`{shown}`, introduced by {statement:?}, is open but nothing uses it")]
    Unused { statement: Statement, shown: String },
    /// A function that calls itself, directly or through other functions:
    /// `cycle` lists them from the first one called again.
    #[error("recursion is not supported: {cycle:?}")]
    Recursive { cycle: Vec<Function> },
    /// The function to infer has no unique live specialization at the stage.
    #[error("{function:?} has no definition to infer")]
    Definition {
        function: Function,
        #[source]
        source: UniqueLiveSpecializationError,
    },
}
