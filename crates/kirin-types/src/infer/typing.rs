use std::collections::HashMap;

use indexmap::IndexMap;
use kirin_ir::{Block, SSAValue, Statement};

use crate::{StaticTermId, StaticVarId};

/// The typing of a function body before simplification: what elaboration builds
/// and simplification answers. It holds the body's types with their index
/// variables, and the constraints those variables must satisfy.
///
/// Two kinds of variable meet here, and the names keep them apart:
/// - a *value* is an SSA value of the body, e.g. `%x`, which exists when the
///   program runs;
/// - an *index variable* is a static variable inside a type, e.g. the `a` in
///   `%x: int(a)`, which only inference sees. Index variables are what
///   simplification binds.
#[derive(Clone, Debug)]
pub struct FunctionTyping {
    /// The function statement we are typing.
    pub function: Statement,
    /// The function's body: elaboration supports a single block.
    pub body: Block,
    /// Every index variable, in order of introduction.
    pub indices: IndexMap<StaticVarId, IndexVar>,
    /// The constraints in program order: an `Equal` or `Prove` may use the
    /// `Assume`s before it.
    pub constraints: Vec<Constraint>,
    /// The types of the function's parameters, in order.
    pub params: Vec<StaticTermId>,
    /// The type assigned to every value.
    pub values: HashMap<SSAValue, StaticTermId>,
    /// The index variables each statement's quantifiers were instantiated
    /// with.
    pub instantiations: HashMap<Statement, Vec<StaticVarId>>,
    /// The types of the values `ret` returns.
    pub returns: Vec<StaticTermId>,
    /// Whether the function is an entry point
    pub runtime: bool,
}

/// What elaboration knows about one index variable of a [`FunctionTyping`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexVar {
    /// What simplification may do with the index variable.
    pub role: IndexRole,
    /// The statement that introduced the index variable, for error messages:
    /// the function itself for one a parameter's annotation names.
    pub origin: Statement,
}

/// The types of index variables found in elaboration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexRole {
    /// Named first in the annotation of a function parameter, e.g. `a` in
    /// `%x: int(a)`. Chosen by the function's caller, so not bound by
    /// simplification.
    Interface,
    /// Like `Interface`, but no caller chooses it: its value is supplied only
    /// when the program runs, as for the entry function's parameters. Not
    /// bound by simplification.
    Runtime,
    /// Introduced inside the body: a statement's instantiated quantifier, or
    /// an index variable named first in a result's annotation. The body's
    /// constraints must determine it: simplification must bind it, and one
    /// it leaves unbound is undetermined, an error.
    Determine,
    /// Like `Determine`, but simplification may leave it unbound, and it then
    /// becomes an implicit parameter of the function, of the given type: e.g.
    /// `int(n)` for a local unknown's index `n`.
    ///
    /// The index of a local unknown, or a callee's implicit quantifier, which
    /// the callee left for its caller to choose.
    Implicit(StaticTermId),
}

/// One constraint of a [`FunctionTyping`]. An `Assume` holds for every
/// constraint after it, so an `Equal` or `Prove` may use exactly the
/// `Assume`s before it. Each constraint records the statement it comes from,
/// for error messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Constraint {
    /// A hypothesis: a proposition the program establishes, i.e. a
    /// statement's assert, which holds once the statement has run.
    Assume {
        prop: StaticTermId,
        origin: Statement,
    },
    /// Two indices that must be equal, from matching a value's type with
    /// the argument or result type of the signature it fills.
    Equal {
        lhs: StaticTermId,
        rhs: StaticTermId,
        origin: Statement,
    },
    /// An obligation: a proposition the program owes, i.e. a statement's
    /// guard, which must hold before it runs.
    Prove {
        prop: StaticTermId,
        origin: Statement,
    },
}
