use kirin::prelude::*;

use crate::PatternStatement;

/// The language a pattern is written in: the statements of `L`, reused
/// as-is, plus the [`PatternStatement`]s.
///
/// Derives every property in Dialect except [`IsTerminator`]: a pattern body
/// is ended by its [`Rewrite`](crate::Rewrite), so a matched terminator of
/// `L` is an ordinary statement of it. That is why the `Dialect` traits are derived one by one
/// instead of with `#[derive(Dialect)]`, which would delegate `is_terminator`
/// too. [`BranchStatement`] has no standalone derive, so it is implemented by hand.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    Hash,
    PrettyPrint,
    HasArguments,
    HasArgumentsMut,
    HasArgumentFields,
    HasResults,
    HasResultsMut,
    HasResultFields,
    HasSymbols,
    HasSymbolsMut,
    HasBlocks,
    HasBlocksMut,
    HasSuccessors,
    HasSuccessorsMut,
    HasCFG,
    HasCFGMut,
    HasModuleSymbols,
    HasDigraphs,
    HasDigraphsMut,
    HasUngraphs,
    HasUngraphsMut,
    IsConstant,
    IsPure,
    IsSpeculatable,
    IsEdge,
    LiftProject,
)]
#[wraps]
#[kirin(type = L::Type)]
pub enum PatternLanguage<L: Dialect> {
    Statement(L),
    Wildcard(PatternStatement<L::Type>),
}

impl<L: Dialect> PatternLanguage<L> {
    /// `stmt` as a statement of the pattern: a statement of `L`, or of a
    /// dialect `L` wraps, as `NewTuple` is a statement of `Tuple`.
    pub fn stmt<Stmt, Route>(stmt: Stmt) -> Self
    where
        Stmt: kirin::ir::Embed<L, Route>,
    {
        Self::Statement(stmt.embed())
    }

    /// The wildcard statement `stmt` as a statement of the pattern, such as
    /// a `Hole` or a `NativeCall`.
    pub fn wildcard<Stmt>(stmt: Stmt) -> Self
    where
        PatternStatement<L::Type>: From<Stmt>,
    {
        Self::Wildcard(PatternStatement::from(stmt))
    }
}

impl<L: Dialect> Dialect for PatternLanguage<L> {
    type Type = L::Type;
    type Signatures = L::Signatures;
}

impl<L: Dialect> IsTerminator for PatternLanguage<L> {
    fn is_terminator(&self) -> bool {
        match self {
            Self::Statement(_) => false,
            Self::Wildcard(statement) => statement.is_terminator(),
        }
    }
}

/// Forwards to the wrapped statement, matching the derived `HasSuccessors`.
impl<L: Dialect> BranchStatement for PatternLanguage<L> {
    fn successor_operands(&self, index: usize) -> Option<&[SSAValue]> {
        match self {
            Self::Statement(stmt) => stmt.successor_operands(index),
            Self::Wildcard(statement) => statement.successor_operands(index),
        }
    }

    fn successor_operands_mut(&mut self, index: usize) -> Option<&mut Vec<SSAValue>> {
        match self {
            Self::Statement(stmt) => stmt.successor_operands_mut(index),
            Self::Wildcard(statement) => statement.successor_operands_mut(index),
        }
    }
}
