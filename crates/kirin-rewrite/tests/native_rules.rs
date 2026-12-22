//! Native statement rules in the driver's sweeps: a fresh copy each sweep,
//! tried in list order with pattern rules.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use kirin::prelude::*;
use kirin_arith::{Arith, ArithKind, ArithType};
use kirin_database::AnalysisCache;
use kirin_ir::walk::WalkResult;
use kirin_ir::{Embed, SSAKind, StatementEquivalence};
use kirin_rewrite::{
    DriverError, NativeRule, PatternRule, RewriteDriver, RewriteSummary, RuleErrorKind, RuleSet,
    StatementRule,
};
use kirin_test_languages::ArithFunctionLanguage as L;
use kirin_wildcard::{PatternLanguage, rewrite_rule};

/// `-(-x)` is `x`.
#[rewrite_rule(language = L)]
fn double_neg() {
    let a = match_stmt![Arith::neg(x)];
    let r = match_stmt![Arith::neg(a)];
    rewrite!(r, {
        replace!(r, x);
    })
}

/// `(x + y) - y` is `x`.
#[rewrite_rule(language = L)]
fn add_then_sub() {
    let a = match_stmt![Arith::add(x, y)];
    let r = match_stmt![Arith::sub(a, y)];
    rewrite!(r, {
        replace!(r, x);
    })
}

/// `a - b` is `a + (-b)`, erasing the `sub`. The opposite of
/// `AddOfNegToSub`: the two undo each other.
#[rewrite_rule(language = L)]
fn sub_to_add_of_neg() {
    let r = match_stmt![Arith::sub(a, b)];
    rewrite!(r, {
        let n = create![Arith::neg(b)];
        let s = create![Arith::add(a, n)];
        replace!(r, s);
        erase!(r);
    })
}

/// `(x + y) - y` is `x`, erasing the `sub`.
#[rewrite_rule(language = L)]
fn add_then_sub_erased() {
    let a = match_stmt![Arith::add(x, y)];
    let r = match_stmt![Arith::sub(a, y)];
    rewrite!(r, {
        replace!(r, x);
        erase!(r);
    })
}

/// `-(-(-(-x)))`: two double negations, the second only once the first is
/// gone.
const FOUR_NEGS: &str = "stage @arith fn @f(i64) -> i64;
specialize @arith fn @f(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = neg %x -> i64;
    %b = neg %a -> i64;
    %c = neg %b -> i64;
    %d = neg %c -> i64;
    ret %d;
  }
}
";

/// If `stmt` is `%r = neg %a` with `%a = neg %x`, `%r` and `%x`.
fn double_neg_at(stage: &StageInfo<L>, stmt: Statement) -> Option<(SSAValue, SSAValue)> {
    let L::Arith(Arith::Neg { operand, result }) = stmt.expect_info(stage).definition() else {
        return None;
    };
    let SSAKind::Result(producer, _) = *operand.expect_info(stage).kind() else {
        return None;
    };
    let L::Arith(Arith::Neg { operand: x, .. }) = producer.expect_info(stage).definition() else {
        return None;
    };
    Some(((*result).into(), *x))
}

/// Folds the first double negation it visits, then no other: a copy kept
/// across sweeps would fold only one in the whole run.
#[derive(Default)]
struct FoldOnce {
    done: bool,
}

impl StatementRule<L> for FoldOnce {
    fn apply(
        &mut self,
        rewriter: &mut Rewriter<'_, L>,
        stmt: Statement,
    ) -> Result<WalkResult, RewriteError> {
        if self.done {
            return Ok(WalkResult::Advance);
        }
        if let Some((r, x)) = double_neg_at(rewriter.stage(), stmt) {
            rewriter.replace_all_uses(r, x)?;
            self.done = true;
        }
        Ok(WalkResult::Advance)
    }
}

/// Ends the sweep at a double negation, where `double_neg` matches, without
/// editing anything.
struct InterruptAtDoubleNeg;

impl StatementRule<L> for InterruptAtDoubleNeg {
    fn apply(
        &mut self,
        rewriter: &mut Rewriter<'_, L>,
        stmt: Statement,
    ) -> Result<WalkResult, RewriteError> {
        Ok(match double_neg_at(rewriter.stage(), stmt) {
            Some(_) => WalkResult::Interrupt,
            None => WalkResult::Advance,
        })
    }
}

/// Erases the first `neg` it visits, which the rewriter refuses while the
/// `neg`'s result is used.
struct EraseUsedNeg;

impl StatementRule<L> for EraseUsedNeg {
    fn apply(
        &mut self,
        rewriter: &mut Rewriter<'_, L>,
        stmt: Statement,
    ) -> Result<WalkResult, RewriteError> {
        if let L::Arith(Arith::Neg { .. }) = stmt.expect_info(rewriter.stage()).definition() {
            rewriter.erase_statement(stmt)?;
        }
        Ok(WalkResult::Advance)
    }
}

/// Rewrites `%r = add %a, %n` with `%n = neg %y` to `%r = sub %a, %y` in
/// place, so `%r`'s statement becomes a statement of another kind.
struct AddOfNegToSub;

impl StatementRule<L> for AddOfNegToSub {
    fn apply(
        &mut self,
        rewriter: &mut Rewriter<'_, L>,
        stmt: Statement,
    ) -> Result<WalkResult, RewriteError> {
        let stage = rewriter.stage();
        let L::Arith(Arith::Add { lhs, rhs, result }) = stmt.expect_info(stage).definition() else {
            return Ok(WalkResult::Advance);
        };
        let SSAKind::Result(producer, _) = *rhs.expect_info(stage).kind() else {
            return Ok(WalkResult::Advance);
        };
        let L::Arith(Arith::Neg { operand: y, .. }) = producer.expect_info(stage).definition()
        else {
            return Ok(WalkResult::Advance);
        };
        let sub = L::from(Arith::new_sub(*lhs, *y, *result));
        rewriter.replace_statement(stmt, sub)?;
        Ok(WalkResult::Advance)
    }
}

/// Erases the first `sub` it visits, which the rewriter refuses while the
/// `sub`'s result is used.
struct EraseUsedSub;

impl StatementRule<L> for EraseUsedSub {
    fn apply(
        &mut self,
        rewriter: &mut Rewriter<'_, L>,
        stmt: Statement,
    ) -> Result<WalkResult, RewriteError> {
        if let L::Arith(Arith::Sub { .. }) = stmt.expect_info(rewriter.stage()).definition() {
            rewriter.erase_statement(stmt)?;
        }
        Ok(WalkResult::Advance)
    }
}

/// Records its name in a shared log at every statement it is tried at,
/// editing nothing.
struct Record {
    name: &'static str,
    log: Rc<RefCell<Vec<&'static str>>>,
}

impl StatementRule<L> for Record {
    fn apply(
        &mut self,
        _rewriter: &mut Rewriter<'_, L>,
        _stmt: Statement,
    ) -> Result<WalkResult, RewriteError> {
        self.log.borrow_mut().push(self.name);
        Ok(WalkResult::Advance)
    }
}

/// A rule set with no pattern rules yet.
fn no_patterns() -> RuleSet<L> {
    RuleSet::build(|_| Vec::<PatternRule<L>>::new()).expect("an empty rule set is valid")
}

/// An empty rule set whose pattern stage holds `double_neg`'s pattern, and
/// the `double_neg` rule, not added yet, so a test can add it before or after
/// other rules.
fn with_double_neg() -> (RuleSet<L>, PatternRule<L>) {
    let mut stage = BuilderStageInfo::<PatternLanguage<L>>::default();
    let rule = double_neg(&mut stage);
    let stage = stage.finalize().expect("the patterns finalize");
    (RuleSet::new(stage), rule)
}

/// Run `rules` over [`FOUR_NEGS`] in pre-order: the printed result and the
/// summary, or the error.
fn run(rules: &RuleSet<L>) -> Result<(String, RewriteSummary), DriverError> {
    run_on(rules, FOUR_NEGS)
}

/// Run `rules` over `source` in pre-order: the printed result and the
/// summary, or the error.
fn run_on(rules: &RuleSet<L>, source: &str) -> Result<(String, RewriteSummary), DriverError> {
    let mut program: Program<StageInfo<L>> = Program::new();
    program.parse(source).expect("the program parses");
    let stage = program.stage_by_name("arith").expect("the stage exists");
    let driver = RewriteDriver::new(rules);
    let mut outcome = None;
    let _ = program.run_pass(stage, |rewriter| {
        let result = driver.run(rewriter);
        outcome = Some(result.clone());
        result
    });
    let summary = outcome.expect("the pass ran")?;
    Ok((program.sprint(), summary))
}

/// What `double_neg` alone rewrites [`FOUR_NEGS`] to.
fn folded() -> String {
    let rules = RuleSet::build(|stage| vec![double_neg(stage)]).expect("the rule is valid");
    run(&rules).expect("the run succeeds").0
}

/// Each sweep's fresh copy folds one more double negation, until a sweep
/// finds none.
#[test]
fn a_statement_rule_is_fresh_each_sweep() {
    let mut rules = no_patterns();
    rules.add_statement_rule(NativeRule::new("fold_once", |_| FoldOnce::default()));
    let (output, summary) = run(&rules).unwrap();
    assert_eq!(output, folded());
    assert_eq!(summary.sweeps, 3);
    assert_eq!(summary.applied, 2);
}

/// At a double negation, the rule added first decides: interrupting before
/// `double_neg` folds it ends the run unchanged, interrupting after still
/// folds both.
#[test]
fn statement_rules_run_in_list_order_with_patterns() {
    let (mut rules, rule) = with_double_neg();
    rules.add_statement_rule(NativeRule::new("interrupt", |_| InterruptAtDoubleNeg));
    rules.add_pattern_rule(rule).unwrap();
    let (output, summary) = run(&rules).unwrap();
    assert_eq!(output, {
        let mut program: Program<StageInfo<L>> = Program::new();
        program.parse(FOUR_NEGS).expect("the program parses");
        program.sprint()
    });
    assert_eq!(summary.sweeps, 1);
    assert_eq!(summary.applied, 0);

    let (mut rules, rule) = with_double_neg();
    rules.add_pattern_rule(rule).unwrap();
    rules.add_statement_rule(NativeRule::new("interrupt", |_| InterruptAtDoubleNeg));
    let (output, summary) = run(&rules).unwrap();
    assert_eq!(output, folded());
    assert_eq!(summary.sweeps, 3);
    assert_eq!(summary.applied, 2);
}

#[test]
fn a_failing_statement_rule_fails_the_run_with_its_name() {
    let mut rules = no_patterns();
    rules.add_statement_rule(NativeRule::new("erase_used_neg", |_| EraseUsedNeg));
    let Err(DriverError::Rewrite { rule, stmt, error }) = run(&rules) else {
        panic!("the run fails with a rewrite error");
    };
    assert_eq!(rule, "erase_used_neg");
    assert_eq!(error, RewriteError::StatementResultsInUse(stmt));
}

/// `%a + (-y)`, with `%a = x + y`: `x`, in two rewrites at `%r`'s visit.
const ADD_OF_NEG: &str = "stage @arith fn @f(i64, i64) -> i64;
specialize @arith fn @f(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    %a = add %x, %y -> i64;
    %n = neg %y -> i64;
    %r = add %a, %n -> i64;
    ret %r;
  }
}
";

/// Once `add_of_neg_to_sub` turns `%r`'s `add` into a `sub`, `add_then_sub`,
/// rooted at `sub`, folds it in the same visit, so `erase_used_sub` after it
/// finds `%r` unused. Trying rules by the kind `%r` had when the visit began
/// would skip `add_then_sub` and fail the run at `erase_used_sub`.
#[test]
fn a_pattern_rule_matches_a_statement_replaced_earlier_in_the_visit() {
    let mut stage = BuilderStageInfo::<PatternLanguage<L>>::default();
    let rule = add_then_sub(&mut stage);
    let stage = stage.finalize().expect("the patterns finalize");
    let mut rules = RuleSet::new(stage);
    rules.add_statement_rule(NativeRule::new("add_of_neg_to_sub", |_| AddOfNegToSub));
    rules.add_pattern_rule(rule).unwrap();
    rules.add_statement_rule(NativeRule::new("erase_used_sub", |_| EraseUsedSub));
    let (output, _) = run_on(&rules, ADD_OF_NEG).unwrap();
    assert_eq!(output, {
        let mut program: Program<StageInfo<L>> = Program::new();
        program
            .parse(
                "stage @arith fn @f(i64, i64) -> i64;
specialize @arith fn @f(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    ret %x;
  }
}
",
            )
            .expect("the program parses");
        program.sprint()
    });
}

/// At a statement that is not an `arith` op, narrows its `i64` operands to
/// `i32`, so each run changes `ret %d`'s operand once.
struct NarrowNonArithOperands;

impl StatementRule<L> for NarrowNonArithOperands {
    fn apply(
        &mut self,
        rewriter: &mut Rewriter<'_, L>,
        stmt: Statement,
    ) -> Result<WalkResult, RewriteError> {
        let definition = stmt.expect_info(rewriter.stage()).definition();
        if matches!(definition, L::Arith(_)) {
            return Ok(WalkResult::Advance);
        }
        let operands: Vec<SSAValue> = definition.arguments().copied().collect();
        for operand in operands {
            if operand.expect_info(rewriter.stage()).ty() == &ArithType::I64 {
                rewriter.set_ssa_type(operand, ArithType::I32)?;
            }
        }
        Ok(WalkResult::Advance)
    }
}

/// Counts its visits to a statement whose result is `i32`.
struct CountI32Results(Rc<Cell<usize>>);

impl StatementRule<L> for CountI32Results {
    fn apply(
        &mut self,
        rewriter: &mut Rewriter<'_, L>,
        stmt: Statement,
    ) -> Result<WalkResult, RewriteError> {
        let stage = rewriter.stage();
        if stmt
            .expect_info(stage)
            .definition()
            .results()
            .any(|result| result.expect_info(stage).ty() == &ArithType::I32)
        {
            self.0.set(self.0.get() + 1);
        }
        Ok(WalkResult::Advance)
    }
}

/// Changing `%d`'s type at `ret`, the last statement visited, counts as an
/// edit, and puts `%d`'s defining `neg`, visited already, back on the
/// worklist, so it is visited with its new type in the same sweep and again
/// in the sweep that confirms the fixpoint.
#[test]
fn a_type_change_is_an_edit_that_revisits_the_value_s_definer() {
    let seen = Rc::new(Cell::new(0));
    let mut rules = no_patterns();
    rules.add_statement_rule(NativeRule::new("narrow", |_| NarrowNonArithOperands));
    let counter = Rc::clone(&seen);
    rules.add_statement_rule(NativeRule::new("count", move |_| {
        CountI32Results(Rc::clone(&counter))
    }));
    let (_, summary) = run(&rules).unwrap();
    assert_eq!(summary.applied, 1);
    assert_eq!(summary.sweeps, 2);
    assert_eq!(seen.get(), 2);
}

/// Retyping a block argument nobody reads still revisits the statement
/// owning the block.
mod retyped_block_argument {
    use kirin_scf::StructuredControlFlow;
    use kirin_test_languages::ScfFunctionLanguage as L;

    use super::*;

    /// A loop whose induction variable `%i` has no uses.
    const LOOP: &str = "stage @arith fn @f(i64, i64, i64) -> i64;
specialize @arith fn @f(i64, i64, i64) -> i64 cfg {
  ^entry(%lo: i64, %hi: i64, %s: i64) {
    %r = for %lo..%hi step %s iter_args() do block ^body(%i: i64) {
      %p = add %lo, %hi -> i64;
      yield %p;
    } -> i64;
    ret %r;
  }
}
";

    /// At a statement in a single-block body, narrows the block's `i64`
    /// arguments to `i32`, so the loop body's `add` changes `%i` once.
    struct NarrowBodyArguments;

    impl StatementRule<L> for NarrowBodyArguments {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            let Some(StatementParent::Block(block)) = *stmt.parent(stage) else {
                return Ok(WalkResult::Advance);
            };
            let block_info = block.expect_info(stage);
            if !matches!(block_info.parent(), Some(BlockParent::Statement(_))) {
                return Ok(WalkResult::Advance);
            }
            let arguments: Vec<SSAValue> = block_info
                .arguments()
                .iter()
                .map(|&argument| SSAValue::from(argument))
                .filter(|argument| argument.expect_info(stage).ty() == &ArithType::I64)
                .collect();
            for argument in arguments {
                rewriter.set_ssa_type(argument, ArithType::I32)?;
            }
            Ok(WalkResult::Advance)
        }
    }

    /// Counts its visits to an `scf.for` whose body argument is `i32`.
    struct CountNarrowedLoops(Rc<Cell<usize>>);

    impl StatementRule<L> for CountNarrowedLoops {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            let L::Scf(StructuredControlFlow::For(op)) = stmt.expect_info(stage).definition()
            else {
                return Ok(WalkResult::Advance);
            };
            if op
                .body()
                .expect_info(stage)
                .arguments()
                .iter()
                .any(|&argument| {
                    SSAValue::from(argument).expect_info(stage).ty() == &ArithType::I32
                })
            {
                self.0.set(self.0.get() + 1);
            }
            Ok(WalkResult::Advance)
        }
    }

    /// The loop is visited before its body, where `%i` is narrowed; the
    /// change puts the loop back on the worklist, so it is seen narrowed in
    /// the same sweep and again in the sweep that confirms the fixpoint.
    #[test]
    fn retyping_an_unused_block_argument_revisits_the_block_s_owner() {
        let seen = Rc::new(Cell::new(0));
        let mut rules = RuleSet::<L>::build(|_| Vec::<PatternRule<L>>::new())
            .expect("an empty rule set is valid");
        rules.add_statement_rule(NativeRule::new("narrow", |_| NarrowBodyArguments));
        let counter = Rc::clone(&seen);
        rules.add_statement_rule(NativeRule::new("count", move |_| {
            CountNarrowedLoops(Rc::clone(&counter))
        }));

        let mut program: Program<StageInfo<L>> = Program::new();
        program.parse(LOOP).expect("the program parses");
        let stage = program.stage_by_name("arith").expect("the stage exists");
        let driver = RewriteDriver::new(&rules);
        let summary = program
            .run_pass(stage, |rewriter| driver.run(rewriter))
            .expect("the pass succeeds");
        assert_eq!(summary.sweeps, 2);
        assert_eq!(seen.get(), 2);
    }
}

/// Once `add_of_neg_to_sub` turns `%r`'s `add` into a `sub`, the visit goes
/// on with the `sub` rules after it, so `add_then_sub_erased` folds `%r`;
/// `sub_to_add_of_neg`, added before it, is not tried. Going back to it would
/// turn the `sub` into an `add` that `add_of_neg_to_sub` turns back, without
/// end. Both pattern rules erase `%r`, so it is gone before its next visit,
/// where every `sub` rule would run.
#[test]
fn a_kind_change_does_not_go_back_to_earlier_rules_of_the_new_kind() {
    let mut stage = BuilderStageInfo::<PatternLanguage<L>>::default();
    let before = sub_to_add_of_neg(&mut stage);
    let after = add_then_sub_erased(&mut stage);
    let stage = stage.finalize().expect("the patterns finalize");
    let mut rules = RuleSet::new(stage);
    rules.add_pattern_rule(before).unwrap();
    rules.add_statement_rule(NativeRule::new("add_of_neg_to_sub", |_| AddOfNegToSub));
    rules.add_pattern_rule(after).unwrap();
    let (output, _) = run_on(&rules, ADD_OF_NEG).unwrap();
    assert_eq!(output, {
        let mut program: Program<StageInfo<L>> = Program::new();
        program
            .parse(
                "stage @arith fn @f(i64, i64) -> i64;
specialize @arith fn @f(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    ret %x;
  }
}
",
            )
            .expect("the program parses");
        program.sprint()
    });
}

/// The kind of `L`'s statements, which its crate does not export by name.
type Kind = <L as StatementEquivalence>::Kind;

/// The program [`ADD_OF_NEG`] parses to, unchanged.
fn add_of_neg() -> String {
    let mut program: Program<StageInfo<L>> = Program::new();
    program.parse(ADD_OF_NEG).expect("the program parses");
    program.sprint()
}

/// A native rule declared for `add` runs at `%r`'s `add`, turning it into a
/// `sub`; declared for `neg` only, it is never tried there, and the program
/// is unchanged. The kinds are `Arith`'s, which the language wraps.
#[test]
fn a_native_rule_with_declared_kinds_runs_only_at_those_kinds() {
    let mut rules = no_patterns();
    rules
        .add_statement_rule_for(
            [ArithKind::Add],
            NativeRule::new("add_of_neg_to_sub", |_| AddOfNegToSub),
        )
        .unwrap();
    let (output, _) = run_on(&rules, ADD_OF_NEG).unwrap();
    assert!(output.contains("= sub %a, %y -> i64;"), "{output}");

    let mut rules = no_patterns();
    rules
        .add_statement_rule_for(
            [ArithKind::Neg],
            NativeRule::new("add_of_neg_to_sub", |_| AddOfNegToSub),
        )
        .unwrap();
    let (output, _) = run_on(&rules, ADD_OF_NEG).unwrap();
    assert_eq!(output, add_of_neg());
}

/// Declare `rule` for `add` in a set over any language wrapping `Arith`.
fn add_for_add<M, Route, F, R>(rules: &mut RuleSet<M>, rule: NativeRule<F>)
where
    M: StatementEquivalence,
    ArithKind: Embed<M::Kind, Route>,
    F: Fn(&AnalysisCache) -> R + 'static,
    R: StatementRule<M> + 'static,
{
    rules
        .add_statement_rule_for([ArithKind::Add], rule)
        .unwrap();
}

/// Code generic over the language declares `add` by `Arith`'s kind.
#[test]
fn generic_code_declares_a_wrapped_kind() {
    let mut rules = no_patterns();
    add_for_add(
        &mut rules,
        NativeRule::new("add_of_neg_to_sub", |_| AddOfNegToSub),
    );
    let (output, _) = run_on(&rules, ADD_OF_NEG).unwrap();
    assert!(output.contains("= sub %a, %y -> i64;"), "{output}");
}

/// Rules declared for `add` and rules for every statement are tried at an
/// `add` in the order they were added, and only the latter at the other
/// statements. `any_first` comes before the `add` list exists and `any`
/// after it; `c`, declaring `add` twice, is tried once.
#[test]
fn declared_native_rules_keep_their_place_in_the_rule_order() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let record = |name| {
        let log = log.clone();
        move |_: &AnalysisCache| Record {
            name,
            log: log.clone(),
        }
    };
    let add = Kind::Arith(ArithKind::Add);
    let mut rules = no_patterns();
    rules.add_statement_rule(NativeRule::new("any_first", record("any_first")));
    rules
        .add_statement_rule_for([add], NativeRule::new("a", record("a")))
        .unwrap();
    rules
        .add_statement_rule_for([add], NativeRule::new("b", record("b")))
        .unwrap();
    rules.add_statement_rule(NativeRule::new("any", record("any")));
    rules
        .add_statement_rule_for([add, add], NativeRule::new("c", record("c")))
        .unwrap();
    run_on(&rules, ADD_OF_NEG).unwrap();
    let at_add = ["any_first", "a", "b", "any", "c"];
    let elsewhere = ["any_first", "any"];
    // The function, `%a`'s `add`, `%n`'s `neg`, `%r`'s `add`, then the `ret`.
    let visits = [&elsewhere[..], &at_add, &elsewhere, &at_add, &elsewhere];
    assert_eq!(*log.borrow(), visits.concat());
}

/// A native rule declaring an empty list of kinds is rejected, naming it.
#[test]
fn a_native_rule_declaring_no_kinds_is_rejected() {
    let mut rules = no_patterns();
    let error = rules
        .add_statement_rule_for(
            [] as [Kind; 0],
            NativeRule::new("add_of_neg_to_sub", |_| AddOfNegToSub),
        )
        .err()
        .expect("the rule is rejected");
    assert_eq!(error.rule.as_deref(), Some("add_of_neg_to_sub"));
    assert_eq!(error.kind, RuleErrorKind::NoRootKinds);
}
