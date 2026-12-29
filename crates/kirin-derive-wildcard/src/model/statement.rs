//! The values and statements a [`RuleModel`](super::RuleModel) is made of.

use proc_macro2::Span;

/// A value a `let` binds: `(name, span)`, with `None`` name for `_`.
pub(crate) type Binding = (Option<syn::Ident>, Span);

/// A value in a [`RuleModel`](super::RuleModel); only the model creates
/// these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ValueId(pub(super) usize);

impl ValueId {
    /// The value's position in its model, unique among the model's values.
    pub fn index(self) -> usize {
        self.0
    }
}

/// A statement in a [`RuleModel`](super::RuleModel); only the model creates
/// these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct StmtId(pub(super) usize);

impl StmtId {
    /// The statement's position in its model, unique among the model's
    /// statements.
    pub fn index(self) -> usize {
        self.0
    }
}

/// One place the rule names a value: the value, and the span of the tokens
/// naming it there, so an error about this use points at it rather than at
/// the value's definition.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Use {
    pub value: ValueId,
    pub span: Span,
}

/// A value used in the rule: one of `stmt`'s results.
#[derive(Debug)]
pub(crate) struct Value {
    /// `None` for an anonymous `_`.
    pub name: Option<syn::Ident>,
    /// Where the value is defined: its name in the `let`, or, for a hole,
    /// its first use.
    pub span: Span,
    /// The statement defining it: the `let` binding it, or, for a hole, the
    /// hole statement.
    pub stmt: StmtId,
}

impl Value {
    /// The value's name as the rule writes it, `_` for an anonymous one.
    pub fn display_name(&self) -> String {
        self.name
            .as_ref()
            .map_or_else(|| "_".to_string(), ToString::to_string)
    }
}

/// One statement of the rule.
#[derive(Debug)]
pub(crate) struct RuleStmt {
    pub span: Span,
    pub kind: StmtKind,
    /// The values its `let` binds, in pattern order.
    pub results: Vec<ValueId>,
}

/// What a [`RuleStmt`] does.
#[derive(Debug)]
pub(crate) enum StmtKind {
    /// A name used without a `let` binding it, or `_` as an argument. Added at
    /// the name's first use and placed in the body before the statement
    /// using it.
    Hole,
    /// `..` in a list argument of a `match_stmt![..]`, standing for zero or
    /// more values. Added where the `..` is written and placed in the body
    /// before the statement using it; its one result marks the position.
    Rest,
    /// A dialect statement: a statement of one of the dialects of the rule's
    /// language, as opposed to the wildcard statements the other kinds
    /// become. It becomes a `PatternLanguage::Statement` in the pattern.
    ///
    /// `let r = match_stmt![Arith::mul(x, c)];`: the matching of a statement
    /// named by its `path`, `Arith::mul`, applied to `args`.
    /// `let s @ (q, rem) = ..` also names the statement itself `s`; that name
    /// only lives in the parser's name table and is mainly used to bind
    /// zero-result statements.
    ///
    /// `let s = create![Arith::add(x, y)];` in a `rewrite!` body builds the
    /// statement instead.
    ///
    /// `args` holds one [`Arg`] per argument field of the statement's
    /// constructor. The results are listed one value at a time in
    /// [`RuleStmt::results`]; `result_fields` says how they fill the
    /// constructor's result fields, in order. A block written in
    /// `create![..]` is an [`Arg::Block`].
    /// `let (q, [r]) = match_stmt![Dialect::stmt(x, [a, b])]` has `args`
    /// `One(x)` and `List([a, b])`, and result fields `One` and a `List`
    /// of 1.
    Dialect {
        path: syn::Path,
        args: Vec<Arg>,
        result_fields: Vec<ResultField>,
    },
    /// `let log_val = log2(val);`: a native function computing values.
    /// `fallible` if the call ends in `?`: the function returns an `Option`
    /// or a `Result`. In the match, `None` fails the match and `Err` the
    /// run; in a `rewrite!` body, both fail the run.
    ///
    /// `unpack` is how the `let` pattern takes the returned value apart into
    /// the results.
    NativeCompute {
        func: syn::Path,
        args: Vec<Use>,
        fallible: bool,
        unpack: Unpack,
    },
    /// Requires `success` to hold. `is_power_of_two(val);` becomes a
    /// [`StmtKind::NativeCompute`] whose anonymous result is `success`,
    /// followed by this.
    Constraint { success: ValueId },
    /// `rewrite!(r, { .. });`: the replacement for the match rooted at the
    /// statement `root`. In the source, `root` may be named directly via a
    /// `let s @ (..)` binding, or by one of its results. `walk_result` is the
    /// [`StmtKind::WalkResult`] the body ends in, if any.
    Rewrite {
        root: StmtId,
        body: Vec<StmtId>,
        walk_result: Option<StmtId>,
    },
    /// `replace!(r, new_r);`: redirect every use of `matched` to `replacement`.
    Replace { matched: Use, replacement: Use },
    /// `erase!(r);`: erase the matched `stmt`, named directly in the source
    /// rule or by one of its results.
    Erase { stmt: StmtId },
    /// The tail expression of a `rewrite!` body: how the driver goes on
    /// walking once the rewrite has run.
    WalkResult(WalkResult),
    /// A block written in a `create![..]`: `{ .. }`, or `|i, acc| { .. }`
    /// for a block with block arguments, which are its results. `stmts` are the
    /// `create![..]`s it holds, in order; the last is its terminator, the
    /// block's tail expression. The statement it is an argument of names it
    /// with an [`Arg::Block`].
    Block { stmts: Vec<StmtId> },
}

/// One argument field of a statement's constructor.
#[derive(Debug, Clone)]
pub(crate) enum Arg {
    /// One value, as `x` or `_` gives it.
    One(Use),
    /// A list `[..]` of values, filling a `Vec` field. The span is the
    /// list's, for errors about the field.
    List(Vec<Use>, Span),
    /// The [`StmtKind::Block`] statement `0`, filling a `Block` field. It
    /// holds no values.
    Block(StmtId),
}

impl Arg {
    /// The values the field holds, in order.
    pub fn uses(&self) -> &[Use] {
        match self {
            Arg::One(value) => std::slice::from_ref(value),
            Arg::List(values, _) => values,
            Arg::Block(_) => &[],
        }
    }
}

/// How a statement's results fill one result field of its constructor.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ResultField {
    /// One value, as `r` or `_` binds it.
    One,
    /// A list `[..]` of `len` values, filling a `Vec` field. `span` is the
    /// list's, for errors about the field.
    List { len: usize, span: Span },
}

/// How a [`StmtKind::WalkResult`] tells the driver to go on.
#[derive(Debug)]
pub(crate) enum WalkResult {
    /// `advance!()`
    Advance,
    /// `skip!()`
    Skip,
    /// `interrupt!()`
    Interrupt,
    /// A native call or a name: the value a native function in the
    /// `rewrite!` body computed.
    Value(Use),
}

/// How a native call's `let` pattern takes the function's value apart, as
/// Rust's own tuple patterns do: `let (lo, (hi, ok)) = f(x)` binds three
/// results. The leaves are the call's results, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unpack {
    /// The whole value is one result, as `v` or `_` binds it.
    Whole,
    /// A tuple, taken apart element by element: `(a,)` binds the element of
    /// a 1-tuple, and `()` binds nothing.
    Tuple(Vec<Unpack>),
}
