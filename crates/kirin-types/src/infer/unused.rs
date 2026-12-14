//! Which open unknowns a function uses, and which of its statements run,
//! which decides it.

use std::collections::HashSet;

use kirin_ir::{Block, Dialect, GetInfo, SSAKind, StageInfo, Statement};

use crate::{
    FunctionTyping, HasTypeSig, IndexSort, InferError, Simplified, StaticRole, StaticSig, Statics,
};

impl FunctionTyping {
    /// Checks that every open unknown is *used*: its index occurs in an
    /// objective among the guards, or in the type of an operand of a
    /// statement that runs. Otherwise the unknown is `Unused`, at the statement
    /// that introduced it.
    ///
    /// An unused open unknown is an error, since its value can never be
    /// determined when the caller resolves its function.
    pub(crate) fn check_used<S, C, L>(
        &self,
        stage: &StageInfo<L>,
        simplified: &Simplified,
        statics: &mut Statics<S, C>,
    ) -> Result<(), InferError<S>>
    where
        S: IndexSort,
        C: StaticSig<S>,
        L: Dialect + HasTypeSig<S, C>,
    {
        let mut used = HashSet::new();
        // objectives count as uses, since they tell a caller's resolve how
        // to determine an index variable
        for guard in &simplified.guards {
            if statics.is_objective(guard.prop) {
                used.extend(statics.free_vars(guard.prop));
            }
        }
        // a static-only statement never runs, so a static assert keeps
        // nothing alive
        let static_only =
            |statement: Statement| statement.definition(stage).role() == StaticRole::StaticOnly;

        for statement in running(stage, self.body, static_only) {
            for operand in statement.definition(stage).arguments() {
                let Some(&ty) = self.values.get(operand) else {
                    // a value without a type is a nested body's block argument,
                    // which elaboration does not support yet
                    continue;
                };
                let ty = simplified.apply(statics, ty);
                // An index variable is used if it's in the free vars of the
                // type of a value that will run (after elimination's
                // bindings have been applied to it)
                used.extend(statics.free_vars(ty));
            }
        }

        // Return an error if there are unused open variables
        for var in &simplified.open {
            if !used.contains(var) {
                return Err(InferError::Unused {
                    statement: self.indices[var].origin,
                    shown: statics.var_name(*var),
                });
            }
        }
        Ok(())
    }
}

/// The statements of `body` that run, given a function that filters those
/// that never do. It is the mark phase of dead-code elimination, each
/// statement visited once:
/// - the roots are the body's terminator and its impure statements;
/// - a statement that runs needs the statements that produce its operands;
/// - the bodies nested in a statement that runs have roots of their own.
///
/// If `never_runs` returns true on a statement, it does not run and keeps
/// nothing alive. Every terminator of a running body runs, so all branch
/// and `yield` operands are kept, which over-approximates. A block argument
/// has no producing statement, so the walk stops there.
fn running<L: Dialect>(
    stage: &StageInfo<L>,
    body: Block,
    never_runs: impl Fn(Statement) -> bool,
) -> Vec<Statement> {
    // the statements of `block` that run whatever their results are used for
    let roots = |block: Block| {
        let mut roots: Vec<Statement> = Vec::new();
        for statement in block.statements(stage) {
            if !statement.definition(stage).is_pure() {
                roots.push(statement);
            }
        }
        roots.extend(block.terminator(stage));
        roots
    };

    let mut worklist = roots(body);
    let mut seen = HashSet::new();
    let mut running = Vec::new();
    while let Some(statement) = worklist.pop() {
        // Don't reinsert a statement into `running``.
        // Filter out statements that never run.
        if !seen.insert(statement) || never_runs(statement) {
            continue;
        }
        running.push(statement);
        let definition = statement.definition(stage);

        // Push the operands into the worklist
        for operand in definition.arguments() {
            if let SSAKind::Result(producer, _) = operand.expect_info(stage).kind() {
                worklist.push(*producer);
            }
        }
        // Also the roots of the blocks that the statement defines
        for &block in definition.blocks() {
            worklist.extend(roots(block));
        }
        for cfg in definition.cfgs() {
            for block in cfg.blocks(stage) {
                worklist.extend(roots(block));
            }
        }
    }
    running
}
