use std::collections::{HashMap, HashSet};

use kirin_ir::{
    Dialect, GetInfo, HasResults, ResultValue, SSAKind, SSAValue, StageInfo, Statement,
    StatementEquivalence,
};
use kirin_wildcard::{PatternLanguage, PatternStatement};

use super::DriverError;
use crate::rule::{Step, is_rest, native_call, producer};
use crate::{CheckedRule, NativeValue, RuleSet};

/// A successful match of one rule: what each pattern value and matched
/// pattern statement stands for in the IR.
pub(crate) struct Match {
    values: HashMap<SSAValue, NativeValue>,
    statements: HashMap<Statement, Statement>,
    /// The IR statements in `statements`, so each is matched by at most one
    /// pattern statement.
    matched: HashSet<Statement>,
}

impl Match {
    /// Match `rule` rooted at `stmt`, then run its checks. `Ok(None)` if the
    /// structure does not match or a check fails.
    pub(crate) fn find<L: StatementEquivalence>(
        rules: &RuleSet<L>,
        rule: &CheckedRule<L>,
        stage: &StageInfo<L>,
        stmt: Statement,
    ) -> Result<Option<Self>, DriverError> {
        let mut found = Self {
            values: HashMap::new(),
            statements: HashMap::new(),
            matched: HashSet::new(),
        };
        if !found.match_statement(rules.patterns(), stage, rule.root(), stmt) {
            return Ok(None);
        }
        found.check(rules, rule, stage, stmt)
    }

    /// What pattern value `value` is bound to.
    pub(crate) fn value<L: Dialect>(
        &self,
        rule: &CheckedRule<L>,
        value: SSAValue,
    ) -> Result<NativeValue, DriverError> {
        self.values
            .get(&value)
            .cloned()
            .ok_or_else(|| DriverError::Unbound {
                rule: rule.name().to_string(),
            })
    }

    /// The IR statement that pattern statement `stmt` matched.
    pub(crate) fn statement(&self, stmt: Statement) -> Option<Statement> {
        self.statements.get(&stmt).copied()
    }

    /// Bind each result of the pattern `native_call` `call` to `found`.
    pub(crate) fn bind_results<L: Dialect>(
        &mut self,
        rule: &CheckedRule<L>,
        patterns: &StageInfo<PatternLanguage<L>>,
        call: Statement,
        name: &str,
        found: Vec<NativeValue>,
    ) -> Result<(), DriverError> {
        let results: Vec<ResultValue> = call
            .expect_info(patterns)
            .definition()
            .results()
            .copied()
            .collect();
        if results.len() != found.len() {
            return Err(DriverError::NativeArity {
                rule: rule.name().to_string(),
                name: name.to_string(),
                expected: results.len(),
                found: found.len(),
            });
        }
        for (result, value) in results.into_iter().zip(found) {
            self.values.insert(result.into(), value);
        }
        Ok(())
    }

    /// Match pattern statement `pattern` against IR statement `stmt`, then
    /// its producers against `stmt`'s.
    ///
    /// Two statements match when [`StatementEquivalence::same_statement`] holds: they are
    /// the same kind of statement with the same attributes, with stage-local
    /// symbols compared by name through their respective tables, and their
    /// operand fields pair up (see [`Self::pair_operands`]). Statements
    /// with bodies or successors are rejected when the rule is built.
    fn match_statement<L: StatementEquivalence>(
        &mut self,
        patterns: &StageInfo<PatternLanguage<L>>,
        stage: &StageInfo<L>,
        pattern: Statement,
        stmt: Statement,
    ) -> bool {
        // Already matched through another operand, as `?c` is twice in
        // `?r = add ?c, ?c`: it must be the same IR statement again.
        if let Some(&bound) = self.statements.get(&pattern) {
            return bound == stmt;
        }
        // Each IR statement is matched by at most one pattern statement: with
        // `?a = neg ?x`, `?b = neg ?y` and `?r = add ?a, ?b`, the IR
        // `%n = neg %x; %s = add %n, %n` does not match, as `?a` and `?b`
        // would both be `%n`'s statement.
        if self.matched.contains(&stmt) {
            return false;
        }
        let Some(info) = stmt.get_info(stage) else {
            return false;
        };
        let concrete = info.definition();
        let PatternLanguage::Statement(definition) = pattern.expect_info(patterns).definition()
        else {
            return false;
        };

        // Step 1: compare the statement kind and its attributes. `same_statement`
        // also checks that each result field holds as many values on both
        // sides, so the `zip` below pairs them all, and hands over each
        // operand field, whose values are paired here.
        let same_symbol = &mut |pattern_symbol, symbol| {
            patterns
                .symbol_table()
                .resolve(pattern_symbol)
                .is_some_and(|name| stage.symbol_table().resolve(symbol) == Some(name))
        };
        let mut operands = Vec::new();
        let same_arguments = &mut |pattern: &[SSAValue], ir: &[SSAValue]| {
            Self::pair_operands(patterns, pattern, ir, &mut operands)
        };
        if !definition.same_statement(concrete, same_symbol, same_arguments) {
            return false;
        }

        // Step 2: record what each pattern value stands for in this match,
        // starting with the results.
        self.statements.insert(pattern, stmt);
        self.matched.insert(stmt);
        for (&pattern_result, &result) in definition.results().zip(concrete.results()) {
            if !self.bind(pattern_result.into(), result.into()) {
                return false;
            }
        }
        // Step 3: follow each operand. A hole takes whatever value is there;
        // a statement of the language must match the IR statement producing
        // that value.
        for (pattern_operand, operand) in operands {
            let Some(producer) = producer(patterns, pattern_operand) else {
                return false;
            };
            match producer.expect_info(patterns).definition() {
                PatternLanguage::Wildcard(PatternStatement::Hole(_)) => {
                    if !self.bind(pattern_operand, operand) {
                        return false;
                    }
                }
                PatternLanguage::Statement(_) => {
                    // The operand must be the same result of the IR statement
                    // matching `producer`, which binds it.
                    let (Some(SSAKind::Result(_, want)), Some(SSAKind::Result(defining, index))) = (
                        pattern_operand.get_info(patterns).map(|i| *i.kind()),
                        operand.get_info(stage).map(|i| *i.kind()),
                    ) else {
                        return false;
                    };
                    if want != index || !self.match_statement(patterns, stage, producer, defining) {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        true
    }

    /// Pair the values of a pattern operand field, `pattern`, with those of
    /// the IR statement's, `ir`, adding each pair to `operands`, or return
    /// false if they cannot pair. Without a rest, the fields hold as many
    /// values each. With one, `ir` holds at least the other pattern values:
    /// those before the rest pair from the start of `ir` and those after it
    /// from the end, and the rest stands for the values in between.
    fn pair_operands<L: Dialect>(
        patterns: &StageInfo<PatternLanguage<L>>,
        pattern: &[SSAValue],
        ir: &[SSAValue],
        operands: &mut Vec<(SSAValue, SSAValue)>,
    ) -> bool {
        let Some(rest) = pattern.iter().position(|&value| is_rest(patterns, value)) else {
            if pattern.len() != ir.len() {
                return false;
            }
            operands.extend(pattern.iter().copied().zip(ir.iter().copied()));
            return true;
        };
        let (before, after) = (&pattern[..rest], &pattern[rest + 1..]);
        if ir.len() < before.len() + after.len() {
            return false;
        }
        operands.extend(before.iter().copied().zip(ir.iter().copied()));
        operands.extend(
            after
                .iter()
                .copied()
                .zip(ir[ir.len() - after.len()..].iter().copied()),
        );
        true
    }

    /// Bind pattern value `pattern` to `value`, or check it already is.
    pub(super) fn bind(&mut self, pattern: SSAValue, value: SSAValue) -> bool {
        self.values
            .entry(pattern)
            .or_insert_with(|| value.into())
            .ssa()
            == Some(value)
    }

    /// Run the pattern body's `native_call`s and `constraint`s, in order,
    /// for the match rooted at `root`.
    fn check<L: StatementEquivalence>(
        mut self,
        rules: &RuleSet<L>,
        rule: &CheckedRule<L>,
        stage: &StageInfo<L>,
        root: Statement,
    ) -> Result<Option<Self>, DriverError> {
        let patterns = rules.patterns();
        for step in rule.checks() {
            match step {
                Step::Native { stmt, function } => {
                    let call = native_call(patterns, *stmt);
                    let args = call
                        .args()
                        .iter()
                        .map(|&arg| self.value(rule, arg))
                        .collect::<Result<Vec<_>, _>>()?;
                    let found = function(stage, &args).map_err(|error| {
                        DriverError::native(rule.name(), call.name(), root, error)
                    })?;
                    let Some(found) = found else {
                        return Ok(None);
                    };
                    self.bind_results(rule, patterns, *stmt, call.name(), found)?;
                }
                Step::Other(stmt) => {
                    let PatternLanguage::Wildcard(PatternStatement::Constraint(constraint)) =
                        stmt.expect_info(patterns).definition()
                    else {
                        unreachable!("CheckedRule::new keeps only calls and constraints as checks")
                    };
                    match self.value(rule, constraint.success())?.get::<bool>() {
                        Some(true) => {}
                        Some(false) => return Ok(None),
                        None => {
                            return Err(DriverError::ConstraintNotBool {
                                rule: rule.name().to_string(),
                            });
                        }
                    }
                }
            }
        }
        Ok(Some(self))
    }
}
