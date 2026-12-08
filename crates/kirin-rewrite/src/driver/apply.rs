use kirin_ir::walk::WalkResult;
use kirin_ir::{
    Block, Dialect, GetInfo, InsertionPoint, RewriteError, Rewriter, SSAValue, StageInfo,
    Statement, StatementEquivalence, StatementParent,
};
use kirin_wildcard::{PatternLanguage, PatternStatement};

use super::{DriverError, Match};
use crate::rule::{Step, native_call};
use crate::{CheckedRule, RuleSet};

impl Match {
    /// Run `rule`'s rewrite body, in order, for this match rooted at `root`,
    /// and return how its walk result says the driver goes on walking.
    ///
    /// A rule building a statement that reads a result of `root` fails with
    /// [`DriverError::BuiltReadsRoot`] before any edit unless `root` is in a
    /// graph: elsewhere the built statement would go before `root`, ahead of
    /// the value it reads.
    pub(crate) fn apply<L: StatementEquivalence>(
        mut self,
        rules: &RuleSet<L>,
        rule: &CheckedRule<L>,
        rewriter: &mut Rewriter<'_, L>,
        root: Statement,
    ) -> Result<WalkResult, DriverError> {
        let patterns = rules.patterns();
        let failed = |error: RewriteError| DriverError::Rewrite {
            rule: rule.name().to_string(),
            stmt: root,
            error,
        };
        // Check whether the root is in a graph.
        let in_block = matches!(
            insertion_point(rewriter.stage(), root),
            InsertionPoint::Before(_)
        );
        if rule.builds_from_root() && in_block {
            return Err(DriverError::BuiltReadsRoot {
                rule: rule.name().to_string(),
                stmt: root,
            });
        }
        for step in rule.actions() {
            match step {
                Step::Native { stmt, function } => {
                    let call = native_call(patterns, *stmt);
                    let args = call
                        .args()
                        .iter()
                        .map(|&arg| self.value(rule, arg))
                        .collect::<Result<Vec<_>, _>>()?;
                    let found = function(rewriter, &args).map_err(|error| {
                        DriverError::native(rule.name(), call.name(), root, error)
                    })?;
                    self.bind_results(rule, patterns, *stmt, call.name(), found)?;
                }
                Step::Other(stmt) => match stmt.expect_info(patterns).definition() {
                    PatternLanguage::Wildcard(PatternStatement::Replace(replace)) => {
                        let matched = self.ssa(rule, replace.matched())?;
                        let replacement = self.ssa(rule, replace.replacement())?;
                        rewriter
                            .replace_all_uses(matched, replacement)
                            .map_err(failed)?;
                    }
                    PatternLanguage::Wildcard(PatternStatement::Erase(erase)) => {
                        let target = self
                            .statement(erase.target())
                            .expect("CheckedRule::new checked `erase` names a matched statement");
                        rewriter.erase_statement(target).map_err(failed)?;
                    }
                    PatternLanguage::Statement(pattern_stmt) => {
                        let definition =
                            self.built(rule, patterns, rewriter, root, pattern_stmt)?;
                        let at = insertion_point(rewriter.stage(), root);
                        rewriter.create(at, definition).map_err(failed)?;
                    }
                    _ => unreachable!("CheckedRule::new rejects other rewrite-body statements"),
                },
            }
        }
        let Some(walk_result) = rule.walk_result() else {
            return Ok(WalkResult::Advance);
        };
        match walk_result.expect_info(patterns).definition() {
            PatternLanguage::Wildcard(PatternStatement::Advance(_)) => Ok(WalkResult::Advance),
            PatternLanguage::Wildcard(PatternStatement::Skip(_)) => Ok(WalkResult::Skip),
            PatternLanguage::Wildcard(PatternStatement::Interrupt(_)) => Ok(WalkResult::Interrupt),
            PatternLanguage::Wildcard(PatternStatement::WalkResultOf(walk)) => self
                .value(rule, walk.value())?
                .get::<WalkResult>()
                .copied()
                .ok_or_else(|| DriverError::NotAWalkResult {
                    rule: rule.name().to_string(),
                }),
            _ => unreachable!("CheckedRule::new rejects other rewrite-body terminators"),
        }
    }

    /// Build the IR statement for the statement `pattern_stmt` of the
    /// rewrite body, or of one of its blocks, without inserting it. `root` is
    /// the root of the match, for errors.
    ///
    /// Each operand is replaced by the value the match bound it to. Each result
    /// is replaced by a fresh value of the pattern result's type, and bound so
    /// later steps can read it. For a `#[rewrite_rule]`, that type is the
    /// placeholder. Each symbol is replaced by the stage's symbol of the same
    /// name; a name the stage does not have fails with
    /// [`DriverError::UnknownSymbol`]. Each block is replaced by a new block
    /// built with [`Self::built_block`], which the statement owns once it is
    /// inserted.
    fn built<L: Dialect>(
        &mut self,
        rule: &CheckedRule<L>,
        patterns: &StageInfo<PatternLanguage<L>>,
        rewriter: &mut Rewriter<'_, L>,
        root: Statement,
        pattern_stmt: &L,
    ) -> Result<L, DriverError> {
        let mut definition = pattern_stmt.clone();
        for block in definition.blocks_mut() {
            *block = self.built_block(rule, patterns, rewriter, root, *block)?;
        }
        for operand in definition.arguments_mut() {
            *operand = self.ssa(rule, *operand)?;
        }
        for result in definition.results_mut() {
            let pattern = SSAValue::from(*result);
            let fresh = rewriter.new_result(pattern.expect_info(patterns).ty().clone());
            self.bind(pattern, fresh.into());
            *result = fresh;
        }
        for symbol in definition.symbols_mut() {
            let name = patterns
                .symbol_table()
                .resolve(*symbol)
                .expect("a pattern's symbols are in its stage's symbol table");
            *symbol = rewriter
                .stage()
                .symbol_table()
                .lookup(name.as_str())
                .ok_or_else(|| DriverError::UnknownSymbol {
                    rule: rule.name().to_string(),
                    name: name.clone(),
                })?;
        }
        Ok(definition)
    }

    /// Build a new block, owned by nothing yet, for the block `pattern_block`
    /// of a statement the rewrite body builds.
    ///
    /// Its arguments get the types of the pattern block's arguments, and each
    /// pattern block argument is bound to the new one, so the block's
    /// statements can read it. Each statement of the pattern block is then
    /// built with [`Self::built`] and inserted in order: the last one, a
    /// terminator of `L`, as the block's terminator, and the others before
    /// it. In the pattern, `PatternLanguage` reports no statement of `L` as a
    /// terminator, so the pattern block holds its terminator as its last
    /// ordinary statement.
    fn built_block<L: Dialect>(
        &mut self,
        rule: &CheckedRule<L>,
        patterns: &StageInfo<PatternLanguage<L>>,
        rewriter: &mut Rewriter<'_, L>,
        root: Statement,
        pattern_block: Block,
    ) -> Result<Block, DriverError> {
        let pattern_args: Vec<SSAValue> = pattern_block
            .expect_info(patterns)
            .arguments()
            .iter()
            .map(|&arg| arg.into())
            .collect();
        let block = rewriter.new_block(
            pattern_args
                .iter()
                .map(|arg| arg.expect_info(patterns).ty().clone()),
        );
        let args: Vec<SSAValue> = block
            .expect_info(rewriter.stage())
            .arguments()
            .iter()
            .map(|&arg| arg.into())
            .collect();
        for (pattern, arg) in pattern_args.into_iter().zip(args) {
            self.bind(pattern, arg);
        }
        for stmt in pattern_block.statements(patterns) {
            let PatternLanguage::Statement(pattern_stmt) = stmt.expect_info(patterns).definition()
            else {
                unreachable!(
                    "CheckedRule::new checks that a built block holds only statements of the language"
                )
            };
            let definition = self.built(rule, patterns, rewriter, root, pattern_stmt)?;
            let at = if definition.is_terminator() {
                InsertionPoint::Terminator(block)
            } else {
                InsertionPoint::BeforeTerminator(block)
            };
            rewriter
                .create(at, definition)
                .map_err(|error| DriverError::Rewrite {
                    rule: rule.name().to_string(),
                    stmt: root,
                    error,
                })?;
        }
        Ok(block)
    }

    /// The SSA value pattern value `value` is bound to.
    fn ssa<L: Dialect>(
        &self,
        rule: &CheckedRule<L>,
        value: SSAValue,
    ) -> Result<SSAValue, DriverError> {
        self.value(rule, value)?
            .ssa()
            .ok_or_else(|| DriverError::NotAnSsaValue {
                rule: rule.name().to_string(),
            })
    }
}

/// Where a statement the rewrite body builds goes: a new member of the graph
/// `root` is in, or else just before `root`, which `create` rejects unless
/// `root` is in a block.
fn insertion_point<L: Dialect>(stage: &StageInfo<L>, root: Statement) -> InsertionPoint {
    let parent = root.get_info(stage).and_then(|_| *root.parent(stage));
    match parent {
        Some(StatementParent::DiGraph(graph)) => InsertionPoint::DiGraph(graph),
        Some(StatementParent::UnGraph(graph)) => InsertionPoint::UnGraph(graph),
        _ => InsertionPoint::Before(root),
    }
}
