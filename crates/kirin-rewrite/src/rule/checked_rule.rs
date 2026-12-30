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
    /// statements producing them, stopping at holes and rests. Every other
    /// statement of the language in the pattern body is rejected, as is
    /// anything the driver cannot run yet.
    ///
    /// A rule may erase its root, which is recorded so the driver can check
    /// it against the walk order (see [`kirin_ir::walk`]). The other
    /// statements a rule may erase are producers of the root. Matched
    /// statements own no bodies, so a producer is never an ancestor of the
    /// root, and no other erase can break the walk in any order.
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
    /// the statements producing them, stopping at holes and rests. Also
    /// returns those holes, which matching binds. Rejects a matched statement
    /// that is not one of the language, owns bodies or successors, reads an
    /// operand that is neither a hole, a rest nor the result of a statement
    /// of the language, or has two rests in one operand list.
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
            for field in definition.argument_fields() {
                let mut rests = 0;
                for &operand in field.values() {
                    match producer(stage, operand).map(|p| (p, p.expect_info(stage).definition())) {
                        Some((hole, PatternLanguage::Wildcard(PatternStatement::Hole(_)))) => {
                            holes.insert(hole);
                        }
                        Some((_, PatternLanguage::Wildcard(PatternStatement::Rest(_)))) => {
                            rests += 1;
                        }
                        Some((producer, PatternLanguage::Statement(_))) => pending.push(producer),
                        _ => {
                            return Err(RuleErrorKind::UnsupportedOperand {
                                position: position(stmt),
                            });
                        }
                    }
                }
                if rests > 1 {
                    return Err(RuleErrorKind::TwoRestsInList {
                        position: position(stmt),
                    });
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
                PatternLanguage::Wildcard(
                    PatternStatement::Hole(_) | PatternStatement::Rest(_),
                ) => {}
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
    /// builds that is a terminator or fails [`Scope::check_built`].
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
        // The rewrite body's scope, which encloses those of the blocks of the
        // statements it builds.
        let mut scope = Scope {
            stage,
            root,
            matched,
            bound_holes,
            parent: None,
            block: rewrite_body,
            // Filled as the loop goes: the built statements and native calls
            // at the top level of the body so far, whose results a later
            // built statement may read. Those in the blocks of a built
            // statement go in the block's own scope.
            earlier: HashSet::new(),
        };
        for (position, stmt) in rewrite_body.statements(stage).enumerate() {
            match stmt.expect_info(stage).definition() {
                PatternLanguage::Statement(definition) => {
                    if definition.is_terminator() {
                        return Err(RuleErrorKind::BuiltTerminator { position });
                    }
                    builds_from_root |= scope
                        .check_built(definition)
                        .map_err(|error| error.at(position))?;
                    scope.earlier.insert(stmt);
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
                    scope.earlier.insert(stmt);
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

/// The values a built statement may read, in the rewrite body or in a block
/// of a statement it builds. Its operands must each be one of:
/// - a result of a `matched` statement;
/// - a hole a matched statement reads (`bound_holes`);
/// - a result of an `earlier` statement of this scope or an enclosing one;
/// - an argument of the `block` of this scope or an enclosing one.
///
/// The rewrite body has a scope with no `parent`. Each block of a built
/// statement gets its own scope, whose `parent` is the scope the statement is
/// built in, so the names a block binds are dropped with it.
struct Scope<'a, L: Dialect> {
    stage: &'a StageInfo<PatternLanguage<L>>,
    root: Statement,
    matched: &'a HashSet<Statement>,
    bound_holes: &'a HashSet<Statement>,
    /// The scope the statement owning `block` is built in; `None` for the
    /// rewrite body.
    parent: Option<&'a Scope<'a, L>>,
    /// The block this scope is for: the rewrite body, which has no
    /// arguments, or a block of a built statement, whose arguments its
    /// statements may read.
    block: Block,
    /// The statements of this scope checked so far: built statements and, in
    /// the rewrite body, native calls. A statement checked later may read
    /// their results. Statements of enclosing scopes are in
    /// their own `earlier`, reached through `parent`.
    earlier: HashSet<Statement>,
}

/// Why a built statement, or one in its blocks, is rejected. The rewrite
/// body's check adds the position of the statement it built with
/// [`BuildError::at`].
enum BuildError {
    WithBodies,
    UnboundOperand,
    WildcardInBlock,
    BlockWithoutTerminator,
    TerminatorInBlock,
}

impl BuildError {
    /// The rule error for this, for the statement at `position` of the
    /// rewrite body.
    fn at(self, position: usize) -> RuleErrorKind {
        match self {
            Self::WithBodies => RuleErrorKind::BuiltStatementWithBodies { position },
            Self::UnboundOperand => RuleErrorKind::UnboundOperand { position },
            Self::WildcardInBlock => RuleErrorKind::WildcardInBlock { position },
            Self::BlockWithoutTerminator => RuleErrorKind::BlockWithoutTerminator { position },
            Self::TerminatorInBlock => RuleErrorKind::TerminatorInBlock { position },
        }
    }
}

impl<L: Dialect> Scope<'_, L> {
    /// This scope and the ones enclosing it, innermost first.
    fn chain(&self) -> impl Iterator<Item = &Self> {
        std::iter::successors(Some(self), |scope| scope.parent)
    }

    /// Check the built statement `definition` and, recursively, the blocks it
    /// owns, returning whether it or a statement in its blocks reads a result
    /// of the root. Rejects one that owns CFGs, graphs or successors, or
    /// reads a value not bound here.
    fn check_built(&self, definition: &L) -> Result<bool, BuildError> {
        if owns_unbuildable_bodies(definition) {
            return Err(BuildError::WithBodies);
        }
        let mut builds_from_root = false;
        for &operand in definition.arguments() {
            let producer = producer(self.stage, operand);
            let bound = match producer {
                // A result of `p`: bound if `p` is matched, a hole a matched
                // statement reads, or checked earlier in this scope or an
                // enclosing one.
                Some(p) => {
                    self.matched.contains(&p)
                        || self.bound_holes.contains(&p)
                        || self.chain().any(|scope| scope.earlier.contains(&p))
                }
                // No producer: a block argument, bound if its block is this
                // scope's or an enclosing scope's.
                None => block_of_argument(self.stage, operand)
                    .is_some_and(|block| self.chain().any(|scope| scope.block == block)),
            };
            if !bound {
                return Err(BuildError::UnboundOperand);
            }
            builds_from_root |= producer == Some(self.root);
        }
        for &block in definition.blocks() {
            builds_from_root |= self.check_block(block)?;
        }
        Ok(builds_from_root)
    }

    /// Check a block of a built statement: it holds only statements of the
    /// language, the last of them a terminator and no other, each checked
    /// with [`Self::check_built`] in the block's own scope, which adds the
    /// block's arguments and the statements before it. In the pattern,
    /// `PatternLanguage` reports every statement of `L` as a non-terminator,
    /// so the `yield` ending a block is its last ordinary statement, and
    /// only a wildcard terminator can fill the block's terminator slot.
    fn check_block(&self, block: Block) -> Result<bool, BuildError> {
        if block.terminator(self.stage).is_some() {
            return Err(BuildError::WildcardInBlock);
        }
        let stmts: Vec<_> = block.statements(self.stage).collect();
        let mut inner = Scope {
            stage: self.stage,
            root: self.root,
            matched: self.matched,
            bound_holes: self.bound_holes,
            parent: Some(self),
            block,
            // Filled as the loop goes with the block's statements so far.
            earlier: HashSet::new(),
        };
        let mut builds_from_root = false;
        for (index, &stmt) in stmts.iter().enumerate() {
            let PatternLanguage::Statement(definition) = stmt.expect_info(self.stage).definition()
            else {
                return Err(BuildError::WildcardInBlock);
            };
            let last = index + 1 == stmts.len();
            match (definition.is_terminator(), last) {
                (false, true) => return Err(BuildError::BlockWithoutTerminator),
                (true, false) => return Err(BuildError::TerminatorInBlock),
                _ => {}
            }
            builds_from_root |= inner.check_built(definition)?;
            inner.earlier.insert(stmt);
        }
        if stmts.is_empty() {
            return Err(BuildError::BlockWithoutTerminator);
        }
        Ok(builds_from_root)
    }
}

/// Whether `stmt` owns blocks, CFGs, graphs or successors.
fn owns_bodies<L: Dialect>(stmt: &L) -> bool {
    stmt.blocks().next().is_some() || owns_unbuildable_bodies(stmt)
}

/// Whether `stmt` owns CFGs, graphs or successors, which the driver cannot
/// build. Blocks it can.
fn owns_unbuildable_bodies<L: Dialect>(stmt: &L) -> bool {
    stmt.cfgs().next().is_some()
        || stmt.digraphs().next().is_some()
        || stmt.ungraphs().next().is_some()
        || stmt.successors().next().is_some()
}

/// The block `value` is an argument of, or `None` if it is not a block
/// argument.
fn block_of_argument<L: Dialect>(stage: &StageInfo<L>, value: SSAValue) -> Option<Block> {
    match value.get_info(stage)?.kind() {
        SSAKind::BlockArgument(block, _) => Some(*block),
        _ => None,
    }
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

/// Whether the pattern value `value` is a `wildcard.rest`'s result.
pub(crate) fn is_rest<L: Dialect>(stage: &StageInfo<PatternLanguage<L>>, value: SSAValue) -> bool {
    producer(stage, value).is_some_and(|p| {
        matches!(
            p.expect_info(stage).definition(),
            PatternLanguage::Wildcard(PatternStatement::Rest(_))
        )
    })
}

/// The statement whose result `value` is, or `None` for a block argument or
/// port.
pub(crate) fn producer<L: Dialect>(stage: &StageInfo<L>, value: SSAValue) -> Option<Statement> {
    match value.get_info(stage)?.kind() {
        SSAKind::Result(stmt, _) => Some(*stmt),
        _ => None,
    }
}
