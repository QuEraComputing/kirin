use kirin::prelude::*;

use crate::StatementRef;

/// Erases a matched statement.
///
/// The statement is held as a [`StatementRef`] rather than through one of its
/// results, so a statement without results can be erased too.
///
/// The statement's results must have no remaining uses when the erase runs:
/// preceding [`Replace`](crate::Replace)s should redirect them, or the pattern
/// should check they are unused. If a result is still used, the rewrite will
/// fail and the pass will quarantine the stage (see
/// [`Quarantined`](kirin::ir::Quarantined)).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, PrettyPrint)]
#[chumsky(format = "$erase {target}")]
#[kirin(builders, type = T)]
pub struct Erase<T: CompileTimeValue> {
    #[kirin(into)]
    target: StatementRef,
    #[kirin(default)]
    marker: std::marker::PhantomData<T>,
}

impl<T: CompileTimeValue> Erase<T> {
    /// The matched statement to erase, a statement of the pattern body.
    pub fn target(&self) -> Statement {
        self.target.0
    }
}
