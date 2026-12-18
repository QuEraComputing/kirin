use kirin::prelude::*;

/// The matched statement an [`Erase`](crate::Erase) or
/// [`Rewrite`](crate::Rewrite) acts on, held as its `Statement` id so that a
/// statement without results can be named too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]

pub struct StatementRef(pub(crate) Statement);

impl From<Statement> for StatementRef {
    fn from(stmt: Statement) -> Self {
        Self(stmt)
    }
}

/// The printer shows the statement's first result, as in
/// `wildcard.erase %r`. A statement without results prints quoted, followed
/// by its 0-based position in the pattern body to tell identical statements
/// apart, as in `wildcard.erase 'effect %n' (#2)`. The quote collapses the
/// statement's nested bodies to `{...}` (see
/// [`Document::print_statement_abbreviated`]).
impl PrettyPrint for StatementRef {
    fn namespaced_pretty_print<'a, L: Dialect + PrettyPrint>(
        &self,
        doc: &'a Document<'a, L>,
        _namespace: &[&str],
    ) -> ArenaDoc<'a>
    where
        L::Type: std::fmt::Display,
    {
        let stage = doc.stage();
        match self.0.results(stage).next() {
            Some(&result) => doc.print_ssa_ref(result),
            None => {
                let position =
                    std::iter::successors(*self.0.prev(stage), |stmt| *stmt.prev(stage)).count();
                doc.text("'")
                    + doc.print_statement_abbreviated(&self.0)
                    + doc.text(format!("' (#{position})"))
            }
        }
    }
}
