//! [`RuleModel::verify`]: the checks that need the whole rule, run once the
//! parser has built it.

use std::collections::HashSet;

use super::RuleModel;
use super::statement::{Arg, StmtId, StmtKind, Use, ValueId};

impl RuleModel {
    /// Check the whole rule, reporting every mistake at once, combined into
    /// one error.
    ///
    /// The match must be exactly what matching needs: only the producers of
    /// the rewrite's root, traversed through operands and stopping at holes
    /// and rests.
    /// Every statement in the match must therefore feed the root.
    ///
    /// The rewrite's body must also use nothing an earlier action of it
    /// removed (see [`Self::check_liveness`]).
    pub(crate) fn verify(&self) -> syn::Result<()> {
        let (root, rewrite_body) = self.rewrite();

        // Track the statements that feed the root.
        let mut matched = HashSet::new();
        self.visit_producers(root, &mut matched)?;

        let mut errors: Option<syn::Error> = None;
        // Closure used to combine errors so that they are all reported together.
        let mut report = |error: syn::Error| match &mut errors {
            Some(all) => all.combine(error),
            None => errors = Some(error),
        };

        // Report the statements that do not feed the root and find any holes
        // that are only read by them.
        let mut unmatched_args = HashSet::new();
        for &id in self.body() {
            let stmt = self.statement(id);
            if let StmtKind::Dialect { args, .. } = &stmt.kind
                && !matched.contains(&id)
            {
                unmatched_args.extend(args.iter().flat_map(Arg::uses).map(|arg| arg.value));
                report(syn::Error::new(
                    stmt.span,
                    "this `match_stmt![..]` does not feed the root of the rewrite, so it is never matched",
                ));
            }
        }

        // Report the holes no statement reads at all.
        for &id in self.body() {
            let stmt = self.statement(id);
            let hole = stmt.results.first().copied();
            if let (StmtKind::Hole, Some(hole)) = (&stmt.kind, hole)
                && !matched.contains(&id)
                && !unmatched_args.contains(&hole)
            {
                let value = self.value(hole);
                let name = value.display_name();
                report(syn::Error::new(
                    value.span,
                    format!(
                        "the hole `{name}` is not an argument of any `match_stmt![..]`, so matching will never bind it"
                    ),
                ));
            }
        }

        self.check_liveness(rewrite_body, &mut report);

        errors.map_or(Ok(()), Err)
    }

    /// Add `stmt_id` to `matched`, recursively visit the statement's operands
    fn visit_producers(&self, stmt_id: StmtId, matched: &mut HashSet<StmtId>) -> syn::Result<()> {
        // End the traversal if previously visited
        if !matched.insert(stmt_id) {
            return Ok(());
        }

        let stmt = self.statement(stmt_id);
        let StmtKind::Dialect { args, .. } = &stmt.kind else {
            return Ok(());
        };

        for arg in args.iter().flat_map(Arg::uses) {
            if matches!(self.defining(arg.value), StmtKind::NativeCompute { .. }) {
                return Err(syn::Error::new(
                    stmt.span,
                    "a matched `match_stmt![..]` cannot take a native function's result as an operand",
                ));
            }
            self.visit_producers(self.value(arg.value).stmt, matched)?;
        }
        Ok(())
    }

    /// Report every use-after-free in the rewrite's `body`, i.e. any reference
    /// to a statement or result that has been replaced or erased, including in
    /// the blocks of the statements it builds.
    fn check_liveness(&self, body: &[StmtId], report: &mut impl FnMut(syn::Error)) {
        let mut replaced = HashSet::new();
        let mut erased = HashSet::new();

        for &id in body {
            match &self.statement(id).kind {
                StmtKind::Dialect { .. } | StmtKind::NativeCompute { .. } => {
                    self.check_reads(id, &replaced, &erased, report);
                }
                StmtKind::Replace {
                    matched,
                    replacement,
                } => {
                    for value in [matched, replacement] {
                        self.check_read(value, &replaced, &erased)
                            .map_or_default(&mut *report);
                    }
                    replaced.insert(matched.value);
                }
                StmtKind::Erase { stmt: target } => {
                    if !erased.insert(*target) {
                        report(syn::Error::new(
                            self.statement(id).span,
                            "the statement this refers to was already erased by `erase!` above",
                        ));
                    }
                }
                StmtKind::Hole
                | StmtKind::Rest
                | StmtKind::Constraint { .. }
                | StmtKind::Rewrite { .. }
                | StmtKind::WalkResult(_)
                | StmtKind::Block { .. } => {}
            }
        }
    }

    /// Report each argument of the statement `id` that was `replaced` or
    /// `erased` before it, and, for a built statement, each in its blocks.
    fn check_reads(
        &self,
        id: StmtId,
        replaced: &HashSet<ValueId>,
        erased: &HashSet<StmtId>,
        report: &mut impl FnMut(syn::Error),
    ) {
        match &self.statement(id).kind {
            StmtKind::Dialect { args, .. } => {
                args.iter()
                    .flat_map(Arg::uses)
                    .filter_map(|arg| self.check_read(arg, replaced, erased))
                    .for_each(&mut *report);
                for arg in args {
                    let &Arg::Block(block) = arg else {
                        continue;
                    };
                    let StmtKind::Block { stmts } = &self.statement(block).kind else {
                        unreachable!("a block field names a block statement");
                    };
                    for &stmt in stmts {
                        self.check_reads(stmt, replaced, erased, report);
                    }
                }
            }
            StmtKind::NativeCompute { args, .. } => {
                args.iter()
                    .filter_map(|arg| self.check_read(arg, replaced, erased))
                    .for_each(&mut *report);
            }
            _ => {}
        }
    }

    /// The error for reading `value` once it was `replaced` or `erased`, if
    /// it was.
    fn check_read(
        &self,
        value: &Use,
        replaced: &HashSet<ValueId>,
        erased: &HashSet<StmtId>,
    ) -> Option<syn::Error> {
        let info = self.value(value.value);
        let name = info.display_name();
        let message = if erased.contains(&info.stmt) {
            format!(
                "`{name}` is a result of a statement erased by `erase!` above and cannot be used afterwards"
            )
        } else if replaced.contains(&value.value) {
            format!("`{name}` was redirected by `replace!` above and cannot be used afterwards")
        } else {
            return None;
        };
        Some(syn::Error::new(value.span, message))
    }
}
