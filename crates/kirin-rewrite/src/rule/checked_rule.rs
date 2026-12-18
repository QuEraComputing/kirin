use std::collections::HashSet;

use kirin_ir::{Block, Dialect, GetInfo, SSAKind, SSAValue, StageInfo, Statement};
use kirin_wildcard::{
    ActionFn, CheckFn, NativeCall, PatternLanguage, PatternRule, PatternStatement,
};

use super::{RuleError, RuleErrorKind};

/// A `wildcard.pattern`, checked once so the driver can run it without
/// re-validating.
///
/// The pattern stays the source of truth: every field is a statement of the
/// [`RuleSet`](crate::RuleSet)'s pattern stage, and the rule only records
/// where the parts of the pattern are. Each `native_call` is resolved to
/// its one function here, so the driver never looks a function up.
pub struct CheckedRule<L: Dialect> {
    name: String,
    /// The statement the match is rooted at.
    root: Statement,
    /// The `native_call`s and `constraint`s of the pattern body, in order.
    checks: Vec<Step<CheckFn<L>>>,
    /// The rewrite body, in order.
    actions: Actions<L>,
    /// Whether the rewrite body erases the root.
    erases_root: bool,
    /// Whether a statement the rewrite body builds reads a result of the
    /// root.
    builds_from_root: bool,
    /// The rewrite body's terminator, saying how the driver goes on walking.
    /// `None` advances.
    walk_result: Option<Statement>,
}

/// The rewrite body's steps, in order.
type Actions<L> = Vec<Step<ActionFn<L>>>;

/// A statement of a pattern or rewrite body, in the order the driver runs
/// them.
pub(crate) enum Step<F> {
    /// A `native_call`, with the function it calls.
    Native { stmt: Statement, function: F },
    /// Any other statement: a `constraint`, `replace`, `erase`, or a
    /// statement the rewrite body builds.
    Other(Statement),
}

impl<L: Dialect> CheckedRule<L> {
    /// The name the pattern was given.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The pattern statement the match is rooted at.
    pub fn root(&self) -> Statement {
        self.root
    }

    pub(crate) fn checks(&self) -> &[Step<CheckFn<L>>] {
        &self.checks
    }

    pub(crate) fn actions(&self) -> &[Step<ActionFn<L>>] {
        &self.actions
    }

    pub(crate) fn walk_result(&self) -> Option<Statement> {
        self.walk_result
    }

    /// Whether the rule erases its root, the statement the driver is
    /// visiting when the rule runs. Only some walk orders allow that, so the
    /// driver checks it against the order of each run.
    pub fn erases_root(&self) -> bool {
        self.erases_root
    }

    /// Whether a statement the rewrite body builds reads a result of the
    /// root. A built statement goes just before the root when the root is in
    /// a block, so the driver rejects such a match; in a graph, order does
    /// not matter.
    pub fn builds_from_root(&self) -> bool {
        self.builds_from_root
    }

    /// Check `rule`'s pattern and record its parts.
    ///
    /// The matched statements are the root and, through their operands, the
    /// statements producing them, stopping at holes. Every other statement
    /// of the language in the pattern body is rejected, as is anything the
    /// driver cannot run yet.
    ///
    /// A rule may erase its root, which is recorded so the driver can check
    /// it against the walk order (see [`kirin_ir::walk`]). The other
    /// statements a rule may erase are producers of the root. Matched
    /// statements own no bodies,
    /// so a producer is never an ancestor of the root, and no other erase can
    /// break the walk in any order.
    pub(crate) fn new(
        stage: &StageInfo<PatternLanguage<L>>,
        natives: PatternRule<L>,
    ) -> Result<Self, RuleError> {
        let pattern = natives.pattern();
        let not_a_pattern = || RuleError {
            rule: None,
            kind: RuleErrorKind::NotAPattern(pattern),
        };
        let info = pattern.get_info(stage).ok_or_else(not_a_pattern)?;
        let PatternLanguage::Wildcard(PatternStatement::Pattern(pattern)) = info.definition()
        else {
            return Err(not_a_pattern());
        };
        let name = stage
            .symbol_table()
            .resolve(pattern.name())
            .cloned()
            .unwrap_or_default();
        let error = |kind| RuleError::new(&name, kind);

        let rewrite = pattern
            .rewrite(stage)
            .ok_or_else(|| error(RuleErrorKind::MissingRewrite))?;
        let body: Vec<Statement> = pattern.body().statements(stage).collect();
        let root = rewrite.root();
        if !body.contains(&root) {
            return Err(error(RuleErrorKind::RootNotInBody));
        }
        let (matched, bound_holes) = Self::matched_statements(stage, root, &body).map_err(error)?;
        let checks = Self::pattern_checks(stage, &natives, &body, &matched).map_err(error)?;
        let (actions, erases_root, builds_from_root) = Self::rewrite_actions(
            stage,
            &natives,
            rewrite.body(),
            root,
            &matched,
            &bound_holes,
        )
        .map_err(error)?;
        let walk_result =
            Self::checked_walk_result(stage, rewrite.body(), &actions).map_err(error)?;

        Ok(Self {
            name,
            root,
            checks,
            actions,
            erases_root,
            builds_from_root,
            walk_result,
        })
    }

    /// Collect the matched statements: the root and, through their operands,
    /// the statements producing them, stopping at holes. Also returns those
    /// holes, which matching binds. Rejects a matched statement that is not
    /// one of the language, owns bodies or successors, or reads an operand
    /// that is neither a hole nor the result of a statement of the language.
    fn matched_statements(
        stage: &StageInfo<PatternLanguage<L>>,
        root: Statement,
        body: &[Statement],
    ) -> Result<(HashSet<Statement>, HashSet<Statement>), RuleErrorKind> {
        let position = |stmt: Statement| body.iter().position(|&s| s == stmt).unwrap_or_default();
        let mut matched = HashSet::new();
        let mut holes = HashSet::new();
        let mut pending = vec![root];
        while let Some(stmt) = pending.pop() {
            if !matched.insert(stmt) {
                continue;
            }
            let PatternLanguage::Statement(definition) = stmt.expect_info(stage).definition()
            else {
                return Err(RuleErrorKind::RootNotInLanguage);
            };
            if owns_bodies(definition) {
                return Err(RuleErrorKind::MatchedStatementWithBodies {
                    position: position(stmt),
                });
            }
            for &operand in definition.arguments() {
                match producer(stage, operand).map(|p| (p, p.expect_info(stage).definition())) {
                    Some((hole, PatternLanguage::Wildcard(PatternStatement::Hole(_)))) => {
                        holes.insert(hole);
                    }
                    Some((producer, PatternLanguage::Statement(_))) => pending.push(producer),
                    _ => {
                        return Err(RuleErrorKind::UnsupportedOperand {
                            position: position(stmt),
                        });
                    }
                }
            }
        }
        Ok((matched, holes))
    }

    /// Check the pattern body and return its `native_call`s and
    /// `constraint`s in order, each `native_call` with its one check
    /// function. Rejects a statement of the language in the body that is not
    /// matched.
    fn pattern_checks(
        stage: &StageInfo<PatternLanguage<L>>,
        natives: &PatternRule<L>,
        body: &[Statement],
        matched: &HashSet<Statement>,
    ) -> Result<Vec<Step<CheckFn<L>>>, RuleErrorKind> {
        let mut checks = Vec::new();
        for (position, &stmt) in body.iter().enumerate() {
            match stmt.expect_info(stage).definition() {
                PatternLanguage::Statement(_) if matched.contains(&stmt) => {}
                PatternLanguage::Statement(_) => {
                    return Err(RuleErrorKind::NotRootProducer { position });
                }
                PatternLanguage::Wildcard(PatternStatement::Hole(_)) => {}
                PatternLanguage::Wildcard(PatternStatement::NativeCall(call)) => {
                    // The call needs exactly one function: none or two
                    // reject the rule.
                    let name = || call.name().to_string();
                    let mut found = natives.checks_of(stmt);
                    let function = match (found.next(), found.next()) {
                        (Some(function), None) => function.clone(),
                        (None, _) => return Err(RuleErrorKind::UnknownCheck(name())),
                        (Some(_), Some(_)) => return Err(RuleErrorKind::TwoChecks(name())),
                    };
                    checks.push(Step::Native { stmt, function });
                }
                PatternLanguage::Wildcard(PatternStatement::Constraint(constraint)) => {
                    let computed = producer(stage, constraint.success()).is_some_and(|p| {
                        matches!(
                            p.expect_info(stage).definition(),
                            PatternLanguage::Wildcard(PatternStatement::NativeCall(_))
                        )
                    });
                    if !computed {
                        return Err(RuleErrorKind::ConstraintWithoutNativeCall { position });
                    }
                    checks.push(Step::Other(stmt));
                }
                _ => return Err(RuleErrorKind::UnexpectedStatement { position }),
            }
        }
        Ok(checks)
    }

    /// Check the rewrite body and return its steps in order, each
    /// `native_call` with its one action function, whether it erases the
    /// root, and whether a statement it builds reads a result of the root.
    /// Rejects a `replace` that does not redirect a matched result, an
    /// `erase` that does not name a matched statement, and a statement it
    /// builds that owns bodies or successors, is a terminator, or reads a
    /// value that neither the match binds nor an earlier statement of the
    /// body provides.
    fn rewrite_actions(
        stage: &StageInfo<PatternLanguage<L>>,
        natives: &PatternRule<L>,
        rewrite_body: Block,
        root: Statement,
        matched: &HashSet<Statement>,
        bound_holes: &HashSet<Statement>,
    ) -> Result<(Actions<L>, bool, bool), RuleErrorKind> {
        let mut actions = Vec::new();
        let mut erases_root = false;
        let mut builds_from_root = false;
        // The built statements and native calls of the body so far, whose
        // results a later built statement may read.
        let mut earlier = HashSet::new();
        for (position, stmt) in rewrite_body.statements(stage).enumerate() {
            match stmt.expect_info(stage).definition() {
                PatternLanguage::Statement(definition) => {
                    if owns_bodies(definition) {
                        return Err(RuleErrorKind::BuiltStatementWithBodies { position });
                    }
                    if definition.is_terminator() {
                        return Err(RuleErrorKind::BuiltTerminator { position });
                    }
                    for &operand in definition.arguments() {
                        // The operand must be bound when the statement is
                        // built: the statement producing it is a matched
                        // statement, a hole a matched statement reads, or a
                        // built statement or native call earlier in the
                        // rewrite body.
                        let producer = producer(stage, operand);
                        let bound = producer.is_some_and(|p| {
                            matched.contains(&p) || bound_holes.contains(&p) || earlier.contains(&p)
                        });
                        if !bound {
                            return Err(RuleErrorKind::UnboundOperand { position });
                        }
                        builds_from_root |= producer == Some(root);
                    }
                    earlier.insert(stmt);
                    actions.push(Step::Other(stmt));
                }
                PatternLanguage::Wildcard(PatternStatement::Replace(replace)) => {
                    let redirects_match =
                        producer(stage, replace.matched()).is_some_and(|p| matched.contains(&p));
                    if !redirects_match {
                        return Err(RuleErrorKind::ReplaceNotMatched { position });
                    }
                    actions.push(Step::Other(stmt));
                }
                PatternLanguage::Wildcard(PatternStatement::Erase(erase)) => {
                    let target = erase.target();
                    erases_root |= target == root;
                    if !matched.contains(&target) {
                        return Err(RuleErrorKind::EraseNotMatched { position });
                    }
                    actions.push(Step::Other(stmt));
                }
                PatternLanguage::Wildcard(PatternStatement::NativeCall(call)) => {
                    // Exactly one function, as for a check.
                    let name = || call.name().to_string();
                    let mut found = natives.actions_of(stmt);
                    let function = match (found.next(), found.next()) {
                        (Some(function), None) => function.clone(),
                        (None, _) => return Err(RuleErrorKind::UnknownAction(name())),
                        (Some(_), Some(_)) => return Err(RuleErrorKind::TwoActions(name())),
                    };
                    earlier.insert(stmt);
                    actions.push(Step::Native { stmt, function });
                }
                _ => return Err(RuleErrorKind::UnexpectedAction { position }),
            }
        }
        Ok((actions, erases_root, builds_from_root))
    }

    /// Check the rewrite body's terminator, if it has one, and return it.
    /// Rejects a terminator that is not a walk result, and a `walk_result`
    /// reading a value no `native_call` of the body computed.
    fn checked_walk_result(
        stage: &StageInfo<PatternLanguage<L>>,
        rewrite_body: Block,
        actions: &[Step<ActionFn<L>>],
    ) -> Result<Option<Statement>, RuleErrorKind> {
        let walk_result = rewrite_body.terminator(stage);
        if let Some(terminator) = walk_result {
            match terminator.expect_info(stage).definition() {
                PatternLanguage::Wildcard(
                    PatternStatement::Advance(_)
                    | PatternStatement::Skip(_)
                    | PatternStatement::Interrupt(_),
                ) => {}
                PatternLanguage::Wildcard(PatternStatement::WalkResultOf(walk)) => {
                    // Only a `native_call` becomes a `Step::Native`.
                    let computed = producer(stage, walk.value()).is_some_and(|p| {
                        actions
                            .iter()
                            .any(|step| matches!(step, Step::Native { stmt, .. } if *stmt == p))
                    });
                    if !computed {
                        return Err(RuleErrorKind::WalkResultWithoutNativeCall);
                    }
                }
                _ => return Err(RuleErrorKind::UnexpectedTerminator),
            }
        }
        Ok(walk_result)
    }
}

/// Whether `stmt` owns blocks, CFGs, graphs or successors.
fn owns_bodies<L: Dialect>(stmt: &L) -> bool {
    stmt.blocks().next().is_some()
        || stmt.cfgs().next().is_some()
        || stmt.digraphs().next().is_some()
        || stmt.ungraphs().next().is_some()
        || stmt.successors().next().is_some()
}

/// The `native_call` a [`Step::Native`] runs.
pub(crate) fn native_call<L: Dialect>(
    patterns: &StageInfo<PatternLanguage<L>>,
    stmt: Statement,
) -> &NativeCall<L::Type> {
    match stmt.expect_info(patterns).definition() {
        PatternLanguage::Wildcard(PatternStatement::NativeCall(call)) => call,
        _ => unreachable!("CheckedRule::new makes `Step::Native` only for native_calls"),
    }
}

/// The statement whose result `value` is, or `None` for a block argument or
/// port.
pub(crate) fn producer<L: Dialect>(stage: &StageInfo<L>, value: SSAValue) -> Option<Statement> {
    match value.get_info(stage)?.kind() {
        SSAKind::Result(stmt, _) => Some(*stmt),
        _ => None,
    }
}
