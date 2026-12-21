//! The driver's worklist: which statements a sweep visits, and how often.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use kirin::prelude::*;
use kirin_arith::Arith;
use kirin_ir::walk::{
    BFS, KeepOrderReverseBFS, PostOrder, PreOrder, ReverseBFS, WalkOrder, WalkResult,
};
use kirin_rewrite::{
    DriverError, NativeRule, PatternRule, RewriteDriver, RewriteSummary, RuleSet, StatementRule,
};
use kirin_test_languages::ArithFunctionLanguage as L;
use kirin_wildcard::rewrite_rule;

/// `-(-x)` is `x`.
#[rewrite_rule(language = L)]
fn double_neg() {
    let a = match_stmt![Arith::neg(x)];
    let r = match_stmt![Arith::neg(a)];
    rewrite!(r, {
        replace!(r, x);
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

/// `x` negated six times: three double negations, each folding only once
/// the one before it has.
const SIX_NEGS: &str = "stage @arith fn @f(i64) -> i64;
specialize @arith fn @f(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = neg %x -> i64;
    %b = neg %a -> i64;
    %c = neg %b -> i64;
    %d = neg %c -> i64;
    %e = neg %d -> i64;
    %f = neg %e -> i64;
    ret %f;
  }
}
";

/// What [`SIX_NEGS`] folds to.
const IDENTITY: &str = "stage @arith fn @f(i64) -> i64;
specialize @arith fn @f(i64) -> i64 cfg {
  ^entry(%x: i64) {
    ret %x;
  }
}
";

/// An `add` of the two arguments.
const ADD: &str = "stage @arith fn @f(i64, i64) -> i64;
specialize @arith fn @f(i64, i64) -> i64 cfg {
  ^entry(%x: i64, %y: i64) {
    %s = add %x, %y -> i64;
    ret %s;
  }
}
";

/// For each sweep, how many times each statement was visited.
type Visits = Rc<RefCell<Vec<HashMap<Statement, usize>>>>;

/// Counts the visits of each statement in its sweep's entry of `visits`,
/// editing nothing.
struct CountVisits {
    visits: Visits,
    sweep: usize,
}

impl CountVisits {
    /// The copy for a new sweep, with an entry of its own.
    fn new(visits: &Visits) -> Self {
        let sweep = visits.borrow().len();
        visits.borrow_mut().push(HashMap::new());
        Self {
            visits: Rc::clone(visits),
            sweep,
        }
    }
}

impl<D: Dialect> StatementRule<D> for CountVisits {
    fn apply(
        &mut self,
        _rewriter: &mut Rewriter<'_, D>,
        stmt: Statement,
    ) -> Result<WalkResult, RewriteError> {
        *self.visits.borrow_mut()[self.sweep]
            .entry(stmt)
            .or_default() += 1;
        Ok(WalkResult::Advance)
    }
}

/// Swaps the operands of every `add`, which changes it at every visit.
struct SwapAddOperands;

impl StatementRule<L> for SwapAddOperands {
    fn apply(
        &mut self,
        rewriter: &mut Rewriter<'_, L>,
        stmt: Statement,
    ) -> Result<WalkResult, RewriteError> {
        if let L::Arith(Arith::Add { lhs, rhs, .. }) =
            *stmt.expect_info(rewriter.stage()).definition()
        {
            rewriter.replace_operand(stmt, 0, rhs)?;
            rewriter.replace_operand(stmt, 1, lhs)?;
        }
        Ok(WalkResult::Advance)
    }
}

/// `input`, parsed and printed back.
fn printed(input: &str) -> String {
    let mut program: Program<StageInfo<L>> = Program::new();
    program.parse(input).expect("the program parses");
    program.sprint()
}

/// Run `driver` over `input`: the printed result and the outcome, and the
/// statements under the function, in pre-order, before the run.
fn run<O: WalkOrder>(
    driver: &RewriteDriver<'_, L, O>,
    input: &str,
) -> (
    String,
    Result<RewriteSummary, DriverError>,
    Vec<Statement>,
    StageStatus,
) {
    let mut program: Program<StageInfo<L>> = Program::new();
    program.parse(input).expect("the program parses");
    let stage = program.stage_by_name("arith").expect("the stage exists");
    let mut outcome = None;
    let mut statements = Vec::new();
    let _ = program.run_pass(stage, |rewriter| {
        let root = rewriter
            .stage()
            .staged_function_arena()
            .iter()
            .flat_map(|function| function.specializations())
            .map(|specialization| *specialization.definition())
            .next()
            .expect("the program has a function");
        statements = PreOrder::schedule(rewriter.stage(), root);
        let result = driver.run(rewriter);
        outcome = Some(result.clone());
        result
    });
    let status = program.stage_status(stage).expect("the stage exists");
    (
        program.sprint(),
        outcome.expect("the pass ran"),
        statements,
        status,
    )
}

/// Each fold changes the next `neg`, which is still in the queue, so one
/// sweep folds the whole chain in every order, and a second finds nothing.
#[test]
fn a_chain_of_folds_finishes_in_one_sweep_in_every_order() {
    fn check<O: WalkOrder>(order: &str) {
        let rules = RuleSet::build(|stage| vec![double_neg(stage)]).unwrap();
        let driver = RewriteDriver::new(&rules).walk_order::<O>();
        let (output, summary, _, _) = run(&driver, SIX_NEGS);
        assert_eq!(output, printed(IDENTITY), "{order}");
        assert_eq!(summary.unwrap().sweeps, 2, "{order}");
    }
    check::<PreOrder>("PreOrder");
    check::<PostOrder>("PostOrder");
    check::<BFS>("BFS");
    check::<ReverseBFS>("ReverseBFS");
    check::<KeepOrderReverseBFS>("KeepOrderReverseBFS");
}

/// Folding `%b` changes `%c`, and folding `%d` changes `ret`, both before
/// their turn: each stays in its place and is visited once. Their owner, the
/// function, is the root, so no edit adds it back.
#[test]
fn a_statement_changed_before_its_turn_is_visited_once() {
    let visits: Visits = Rc::default();
    let mut rules = RuleSet::build(|stage| vec![double_neg(stage)]).unwrap();
    let counting = Rc::clone(&visits);
    rules.add_statement_rule(NativeRule::new("count_visits", move |_| {
        CountVisits::new(&counting)
    }));
    let (_, summary, statements, _) = run(&RewriteDriver::new(&rules), FOUR_NEGS);
    assert_eq!(summary.unwrap().sweeps, 2);

    let [function, a, b, c, d, ret] = statements[..] else {
        panic!("the function has five statements");
    };
    let first_sweep = &visits.borrow()[0];
    assert_eq!(first_sweep[&function], 1);
    for stmt in [a, b, c, d, ret] {
        assert_eq!(first_sweep[&stmt], 1);
    }
}

/// A rule changing a statement at every visit adds it back every time, so
/// the sweep never ends on its own.
#[test]
fn a_sweep_rewriting_without_end_fails_the_run() {
    let mut rules = RuleSet::build(|_| Vec::<PatternRule<L>>::new()).unwrap();
    rules.add_statement_rule(NativeRule::new("swap_add_operands", |_| SwapAddOperands));
    let driver = RewriteDriver::new(&rules).max_rewrites_per_sweep(10);
    let (_, outcome, statements, status) = run(&driver, ADD);
    assert_eq!(
        outcome,
        Err(DriverError::RewritesExhausted {
            root: statements[0],
            rewrites: 11,
        })
    );
    assert_eq!(status, StageStatus::Poisoned);
}

/// [`FOUR_NEGS`] after `run_at` on `%b` alone: `%b`'s fold changes `%c`,
/// which is not under `%b`, so `%d`, which would fold now, is left as is.
const FOLDED_AT_B: &str = "stage @arith fn @f(i64) -> i64;
specialize @arith fn @f(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %a = neg %x -> i64;
    %b = neg %a -> i64;
    %c = neg %x -> i64;
    %d = neg %c -> i64;
    ret %d;
  }
}
";

/// An edit under the root names statements outside it, here `%c`, its owner
/// and its user `%d`: none of them is visited.
#[test]
fn run_at_visits_only_the_tree_under_its_root() {
    let visits: Visits = Rc::default();
    let mut rules = RuleSet::build(|stage| vec![double_neg(stage)]).unwrap();
    let counting = Rc::clone(&visits);
    rules.add_statement_rule(NativeRule::new("count_visits", move |_| {
        CountVisits::new(&counting)
    }));
    let driver = RewriteDriver::new(&rules);

    let mut program: Program<StageInfo<L>> = Program::new();
    program.parse(FOUR_NEGS).expect("the program parses");
    let stage = program.stage_by_name("arith").expect("the stage exists");
    let mut b = None;
    program
        .run_pass(stage, |rewriter| {
            let root = rewriter
                .stage()
                .staged_function_arena()
                .iter()
                .flat_map(|function| function.specializations())
                .map(|specialization| *specialization.definition())
                .next()
                .expect("the program has a function");
            let [_, _, stmt, ..] = PreOrder::schedule(rewriter.stage(), root)[..] else {
                panic!("the function has statements");
            };
            b = Some(stmt);
            driver.run_at(rewriter, stmt)
        })
        .expect("the pass succeeds");

    assert_eq!(program.sprint(), printed(FOLDED_AT_B));
    let b = b.expect("the pass ran");
    for sweep in visits.borrow().iter() {
        assert_eq!(sweep.keys().copied().collect::<Vec<_>>(), vec![b]);
        assert_eq!(sweep[&b], 1);
    }
}

/// A statement moved out of the root's tree while still in the queue.
mod moved_out_of_the_root {
    use kirin_scf::StructuredControlFlow;
    use kirin_test_languages::ScfFunctionLanguage as L;

    use super::*;

    /// A loop whose body computes `%p` before its `yield`.
    const LOOP: &str = "stage @arith fn @f(i64, i64, i64) -> i64;
specialize @arith fn @f(i64, i64, i64) -> i64 cfg {
  ^entry(%lo: i64, %hi: i64, %s: i64) {
    %r = for %lo..%hi step %s iter_args() do block ^body(%i: i64) {
      %p = add %lo, %hi -> i64;
      yield %i;
    } -> i64;
    ret %r;
  }
}
";

    /// At an `scf.for`, moves the first statement of its body in front of
    /// it if that statement is a loop-invariant `add`: none of its operands
    /// is defined in the loop. An `add` is pure, so computing it even when
    /// the loop runs zero times changes nothing.
    struct Hoist;

    impl StatementRule<L> for Hoist {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            let L::Scf(StructuredControlFlow::For(for_stmt)) = stmt.expect_info(stage).definition()
            else {
                return Ok(WalkResult::Advance);
            };
            let body = for_stmt.body();
            let Some(first) = body.statements(stage).next() else {
                return Ok(WalkResult::Advance);
            };
            let L::Arith(Arith::Add { lhs, rhs, .. }) = *first.expect_info(stage).definition()
            else {
                return Ok(WalkResult::Advance);
            };
            let defined_in_loop =
                |operand: SSAValue| match operand.get_info(stage).map(|v| *v.kind()) {
                    Some(SSAKind::BlockArgument(block, _)) => block == body,
                    Some(SSAKind::Result(producer, _)) => producer.is_within(stage, stmt),
                    _ => false,
                };
            if !defined_in_loop(lhs) && !defined_in_loop(rhs) {
                rewriter.move_before(first, stmt)?;
            }
            Ok(WalkResult::Advance)
        }
    }

    /// Counts the statements it is handed, by statement.
    struct CountVisits(Rc<RefCell<HashMap<Statement, usize>>>);

    impl StatementRule<L> for CountVisits {
        fn apply(
            &mut self,
            _rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            *self.0.borrow_mut().entry(stmt).or_default() += 1;
            Ok(WalkResult::Advance)
        }
    }

    /// The loop is visited before its body, so the hoist moves `%p` out of
    /// the root's tree while `%p` is still in the queue: no rule is handed
    /// it.
    #[test]
    fn run_at_skips_a_statement_moved_out_of_its_root() {
        let visits: Rc<RefCell<HashMap<Statement, usize>>> = Rc::default();
        let mut rules = RuleSet::<L>::build(|_| Vec::<PatternRule<L>>::new()).unwrap();
        rules.add_statement_rule(NativeRule::new("hoist", |_| Hoist));
        let counting = Rc::clone(&visits);
        rules.add_statement_rule(NativeRule::new("count_visits", move |_| {
            CountVisits(Rc::clone(&counting))
        }));
        let driver = RewriteDriver::new(&rules);

        let mut program: Program<StageInfo<L>> = Program::new();
        program.parse(LOOP).expect("the program parses");
        let stage = program.stage_by_name("arith").expect("the stage exists");
        let mut p = None;
        program
            .run_pass(stage, |rewriter| {
                let function = rewriter
                    .stage()
                    .staged_function_arena()
                    .iter()
                    .flat_map(|function| function.specializations())
                    .map(|specialization| *specialization.definition())
                    .next()
                    .expect("the program has a function");
                let [_, for_stmt, stmt, ..] = PreOrder::schedule(rewriter.stage(), function)[..]
                else {
                    panic!("the function has a loop");
                };
                p = Some(stmt);
                driver.run_at(rewriter, for_stmt)
            })
            .expect("the pass succeeds");

        let p = p.expect("the pass ran");
        assert_eq!(visits.borrow().get(&p), None);
    }

    /// At an `add` in an `scf.for` body, moves the `add` in front of the
    /// loop.
    struct HoistSelf;

    impl StatementRule<L> for HoistSelf {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            if !matches!(
                stmt.expect_info(stage).definition(),
                L::Arith(Arith::Add { .. })
            ) {
                return Ok(WalkResult::Advance);
            }
            let Some(owner) = stmt.owner(stage) else {
                return Ok(WalkResult::Advance);
            };
            if matches!(
                owner.expect_info(stage).definition(),
                L::Scf(StructuredControlFlow::For(_))
            ) {
                rewriter.move_before(stmt, owner)?;
            }
            Ok(WalkResult::Advance)
        }
    }

    /// `%p` hoists itself out of the root's tree during its own visit: the
    /// rule after the hoist is not handed it.
    #[test]
    fn run_at_stops_visiting_a_statement_its_rule_moves_out_of_the_root() {
        let visits: Rc<RefCell<HashMap<Statement, usize>>> = Rc::default();
        let mut rules = RuleSet::<L>::build(|_| Vec::<PatternRule<L>>::new()).unwrap();
        rules.add_statement_rule(NativeRule::new("hoist_self", |_| HoistSelf));
        let counting = Rc::clone(&visits);
        rules.add_statement_rule(NativeRule::new("count_visits", move |_| {
            CountVisits(Rc::clone(&counting))
        }));
        let driver = RewriteDriver::new(&rules);

        let mut program: Program<StageInfo<L>> = Program::new();
        program.parse(LOOP).expect("the program parses");
        let stage = program.stage_by_name("arith").expect("the stage exists");
        let mut p = None;
        program
            .run_pass(stage, |rewriter| {
                let function = rewriter
                    .stage()
                    .staged_function_arena()
                    .iter()
                    .flat_map(|function| function.specializations())
                    .map(|specialization| *specialization.definition())
                    .next()
                    .expect("the program has a function");
                let [_, for_stmt, stmt, ..] = PreOrder::schedule(rewriter.stage(), function)[..]
                else {
                    panic!("the function has a loop");
                };
                p = Some(stmt);
                driver.run_at(rewriter, for_stmt)
            })
            .expect("the pass succeeds");

        let p = p.expect("the pass ran");
        assert_eq!(visits.borrow().get(&p), None);
    }

    /// [`LOOP`] with a statement `%q` in front of the loop.
    const LOOP_AFTER_Q: &str = "stage @arith fn @f(i64, i64, i64) -> i64;
specialize @arith fn @f(i64, i64, i64) -> i64 cfg {
  ^entry(%lo: i64, %hi: i64, %s: i64) {
    %q = add %lo, %lo -> i64;
    %r = for %lo..%hi step %s iter_args() do block ^body(%i: i64) {
      %p = add %lo, %hi -> i64;
      yield %i;
    } -> i64;
    ret %r;
  }
}
";

    /// At an `scf.for`, first moves the loop in front of the statement before
    /// it, then applies [`Hoist`].
    struct ReorderThenHoist;

    impl StatementRule<L> for ReorderThenHoist {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            if !matches!(
                stmt.expect_info(stage).definition(),
                L::Scf(StructuredControlFlow::For(_))
            ) {
                return Ok(WalkResult::Advance);
            }
            if let Some(prev) = *stmt.prev(stage) {
                rewriter.move_before(stmt, prev)?;
            }
            Hoist.apply(rewriter, stmt)
        }
    }

    /// Moving the root puts its own block among the move destinations; the
    /// hoist then moves `%p` into that block. `%p` has still left the root's
    /// tree: no rule is handed it.
    #[test]
    fn run_at_skips_a_statement_moved_beside_its_moved_root() {
        let visits: Rc<RefCell<HashMap<Statement, usize>>> = Rc::default();
        let mut rules = RuleSet::<L>::build(|_| Vec::<PatternRule<L>>::new()).unwrap();
        rules.add_statement_rule(NativeRule::new("reorder_then_hoist", |_| ReorderThenHoist));
        let counting = Rc::clone(&visits);
        rules.add_statement_rule(NativeRule::new("count_visits", move |_| {
            CountVisits(Rc::clone(&counting))
        }));
        let driver = RewriteDriver::new(&rules);

        let mut program: Program<StageInfo<L>> = Program::new();
        program.parse(LOOP_AFTER_Q).expect("the program parses");
        let stage = program.stage_by_name("arith").expect("the stage exists");
        let mut p = None;
        program
            .run_pass(stage, |rewriter| {
                let function = rewriter
                    .stage()
                    .staged_function_arena()
                    .iter()
                    .flat_map(|function| function.specializations())
                    .map(|specialization| *specialization.definition())
                    .next()
                    .expect("the program has a function");
                let [_, _, for_stmt, stmt, ..] = PreOrder::schedule(rewriter.stage(), function)[..]
                else {
                    panic!("the function has a loop");
                };
                p = Some(stmt);
                driver.run_at(rewriter, for_stmt)
            })
            .expect("the pass succeeds");

        let p = p.expect("the pass ran");
        assert_eq!(visits.borrow().get(&p), None);
    }

    /// Two functions: `@f` computes a sum, and `@g` returns its first
    /// argument.
    const TWO_FUNCTIONS: &str = "stage @arith fn @f(i64, i64) -> i64;
stage @arith fn @g(i64, i64) -> i64;
specialize @arith fn @f(i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64) {
    %s = add %a, %b -> i64;
    ret %s;
  }
}
specialize @arith fn @g(i64, i64) -> i64 cfg {
  ^entry(%c: i64, %d: i64) {
    ret %c;
  }
}
";

    /// At a function whose body has blocks, moves them all after `anchor`,
    /// a block of another function.
    struct SpliceAway {
        anchor: Block,
    }

    impl StatementRule<L> for SpliceAway {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            let L::Function { body, .. } = *stmt.expect_info(stage).definition() else {
                return Ok(WalkResult::Advance);
            };
            if body.blocks(stage).next().is_some() {
                rewriter.splice_cfg_after(body, self.anchor)?;
            }
            Ok(WalkResult::Advance)
        }
    }

    /// `@f` is visited before its body, so the splice moves the body's
    /// statements into `@g`, out of the root's tree, while they are still in
    /// the queue: no rule is handed them.
    #[test]
    fn run_at_skips_statements_spliced_out_of_its_root() {
        let visits: Rc<RefCell<HashMap<Statement, usize>>> = Rc::default();
        let mut program: Program<StageInfo<L>> = Program::new();
        program.parse(TWO_FUNCTIONS).expect("the program parses");
        let stage = program.stage_by_name("arith").expect("the stage exists");
        let mut body = Vec::new();
        program
            .run_pass(stage, |rewriter| {
                let [f, g] = rewriter
                    .stage()
                    .staged_function_arena()
                    .iter()
                    .flat_map(|function| function.specializations())
                    .map(|specialization| *specialization.definition())
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("the program has two functions");
                };
                let L::Function { body: g_body, .. } =
                    *g.expect_info(rewriter.stage()).definition()
                else {
                    panic!("`@g` is a function");
                };
                let anchor = g_body
                    .blocks(rewriter.stage())
                    .next()
                    .expect("`@g` has a block");
                body = PreOrder::schedule(rewriter.stage(), f)[1..].to_vec();

                let mut rules = RuleSet::<L>::build(|_| Vec::<PatternRule<L>>::new()).unwrap();
                rules.add_statement_rule(NativeRule::new("splice_away", move |_| SpliceAway {
                    anchor,
                }));
                let counting = Rc::clone(&visits);
                rules.add_statement_rule(NativeRule::new("count_visits", move |_| {
                    CountVisits(Rc::clone(&counting))
                }));
                RewriteDriver::new(&rules).run_at(rewriter, f)
            })
            .expect("the pass succeeds");

        assert_eq!(body.len(), 2, "`@f`'s body has an add and a ret");
        for stmt in body {
            assert_eq!(visits.borrow().get(&stmt), None);
        }
    }

    /// [`LOOP`] with a second loop `B` after it.
    const LOOP_THEN_B: &str = "stage @arith fn @f(i64, i64, i64) -> i64;
specialize @arith fn @f(i64, i64, i64) -> i64 cfg {
  ^entry(%lo: i64, %hi: i64, %s: i64) {
    %r = for %lo..%hi step %s iter_args() do block ^body(%i: i64) {
      %p = add %lo, %hi -> i64;
      yield %i;
    } -> i64;
    %t = for %lo..%hi step %s iter_args() do block ^b_body(%j: i64) {
      yield %j;
    } -> i64;
    ret %r;
  }
}
";

    /// At an `add` whose loop is followed by a second loop: moves the
    /// second loop into the first, just before the `add`, then moves the
    /// `add` into the second loop, just before its `yield`.
    ///
    /// ```text
    /// before:  for { %p; yield }   for { yield }
    /// after:   for { for { %p; yield }; yield }
    /// ```
    struct NestInNextLoop;

    impl StatementRule<L> for NestInNextLoop {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            if !matches!(
                stmt.expect_info(stage).definition(),
                L::Arith(Arith::Add { .. })
            ) {
                return Ok(WalkResult::Advance);
            }
            let Some(owner) = stmt.owner(stage) else {
                return Ok(WalkResult::Advance);
            };
            let Some(next) = *owner.next(stage) else {
                return Ok(WalkResult::Advance);
            };
            let L::Scf(StructuredControlFlow::For(for_stmt)) = next.expect_info(stage).definition()
            else {
                return Ok(WalkResult::Advance);
            };
            let yield_stmt = for_stmt.body().terminator(stage).expect("`B` has a yield");
            rewriter.move_before(next, stmt)?;
            rewriter.move_before(stmt, yield_stmt)?;
            Ok(WalkResult::Advance)
        }
    }

    /// At an `add` in a loop that is itself in a loop: moves the inner loop
    /// out, just after the outer one, taking the `add` with it.
    ///
    /// ```text
    /// before:  for { for { %p; yield }; yield }
    /// after:   for { yield }   for { %p; yield }
    /// ```
    struct UnnestOwner;

    impl StatementRule<L> for UnnestOwner {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            if !matches!(
                stmt.expect_info(stage).definition(),
                L::Arith(Arith::Add { .. })
            ) {
                return Ok(WalkResult::Advance);
            }
            let is_loop = |s: Statement| {
                matches!(
                    s.expect_info(stage).definition(),
                    L::Scf(StructuredControlFlow::For(_))
                )
            };
            let Some(inner) = stmt.owner(stage).filter(|&s| is_loop(s)) else {
                return Ok(WalkResult::Advance);
            };
            let Some(outer) = inner.owner(stage).filter(|&s| is_loop(s)) else {
                return Ok(WalkResult::Advance);
            };
            rewriter.move_after(inner, outer)?;
            Ok(WalkResult::Advance)
        }
    }

    /// While `%p` is visited, one rule moves `B` into the root `A` and `%p`
    /// into `B`, and the next moves `B` back beside `A`, taking `%p` with
    /// it. `B` was outside the root when the visit began, yet moving it took
    /// `%p` out: the rule after it is not handed `%p`.
    #[test]
    fn run_at_stops_visiting_a_statement_moved_out_with_a_loop_moved_in() {
        let visits: Rc<RefCell<HashMap<Statement, usize>>> = Rc::default();
        let mut rules = RuleSet::<L>::build(|_| Vec::<PatternRule<L>>::new()).unwrap();
        rules.add_statement_rule(NativeRule::new("nest_in_next_loop", |_| NestInNextLoop));
        rules.add_statement_rule(NativeRule::new("unnest_owner", |_| UnnestOwner));
        let counting = Rc::clone(&visits);
        rules.add_statement_rule(NativeRule::new("count_visits", move |_| {
            CountVisits(Rc::clone(&counting))
        }));
        let driver = RewriteDriver::new(&rules);

        let mut program: Program<StageInfo<L>> = Program::new();
        program.parse(LOOP_THEN_B).expect("the program parses");
        let stage = program.stage_by_name("arith").expect("the stage exists");
        let mut p = None;
        program
            .run_pass(stage, |rewriter| {
                let function = rewriter
                    .stage()
                    .staged_function_arena()
                    .iter()
                    .flat_map(|function| function.specializations())
                    .map(|specialization| *specialization.definition())
                    .next()
                    .expect("the program has a function");
                let [_, for_stmt, stmt, ..] = PreOrder::schedule(rewriter.stage(), function)[..]
                else {
                    panic!("the function has a loop");
                };
                p = Some(stmt);
                driver.run_at(rewriter, for_stmt)
            })
            .expect("the pass succeeds");

        let p = p.expect("the pass ran");
        assert_eq!(visits.borrow().get(&p), None);
    }

    /// `@f` computes `%p`; `@g`'s body holds a loop `X`; `@h` returns its
    /// argument.
    const SPLICE_SOURCE_AND_TARGET: &str = "stage @arith fn @f(i64, i64) -> i64;
stage @arith fn @g(i64, i64, i64) -> i64;
stage @arith fn @h(i64) -> i64;
specialize @arith fn @f(i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64) {
    %p = add %a, %b -> i64;
    ret %a;
  }
}
specialize @arith fn @g(i64, i64, i64) -> i64 cfg {
  ^g_entry(%lo: i64, %hi: i64, %s: i64) {
    %x = for %lo..%hi step %s iter_args() do block ^x_body(%i: i64) {
      yield %i;
    } -> i64;
    ret %x;
  }
}
specialize @arith fn @h(i64) -> i64 cfg {
  ^h_entry(%c: i64) {
    ret %c;
  }
}
";

    /// At an `add`, moves the blocks of `source` after the `add`'s block,
    /// then the `add` to the end of `x`'s body, if `source` has blocks.
    struct SpliceInThenNest {
        source: CFG,
        x: Statement,
    }

    impl StatementRule<L> for SpliceInThenNest {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            if !matches!(
                stmt.expect_info(stage).definition(),
                L::Arith(Arith::Add { .. })
            ) || self.source.blocks(stage).next().is_none()
            {
                return Ok(WalkResult::Advance);
            }
            let Some(StatementParent::Block(block)) = *stmt.parent(stage) else {
                return Ok(WalkResult::Advance);
            };
            let L::Scf(StructuredControlFlow::For(for_stmt)) =
                self.x.expect_info(stage).definition()
            else {
                panic!("`x` is a loop");
            };
            let yield_stmt = for_stmt.body().terminator(stage).expect("`x` has a yield");
            rewriter.splice_cfg_after(self.source, block)?;
            rewriter.move_before(stmt, yield_stmt)?;
            Ok(WalkResult::Advance)
        }
    }

    /// At an `add` in `x`'s body, moves `x` in front of `anchor`.
    struct MoveLoopAway {
        x: Statement,
        anchor: Statement,
    }

    impl StatementRule<L> for MoveLoopAway {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            if stmt.owner(rewriter.stage()) == Some(self.x) {
                rewriter.move_before(self.x, self.anchor)?;
            }
            Ok(WalkResult::Advance)
        }
    }

    /// While `%p` is visited, one rule splices `@g`'s blocks into the root
    /// `@f` and moves `%p` into the loop `X` they hold, and the next moves
    /// `X` into `@h`, taking `%p` with it. The splice records no move for
    /// `X` itself, yet moving `X` took `%p` out: the rule after it is not
    /// handed `%p`.
    #[test]
    fn run_at_stops_visiting_a_statement_moved_out_with_a_spliced_in_loop() {
        let visits: Rc<RefCell<HashMap<Statement, usize>>> = Rc::default();
        let mut program: Program<StageInfo<L>> = Program::new();
        program
            .parse(SPLICE_SOURCE_AND_TARGET)
            .expect("the program parses");
        let stage = program.stage_by_name("arith").expect("the stage exists");
        let mut p = None;
        program
            .run_pass(stage, |rewriter| {
                let [f, g, h] = rewriter
                    .stage()
                    .staged_function_arena()
                    .iter()
                    .flat_map(|function| function.specializations())
                    .map(|specialization| *specialization.definition())
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("the program has three functions");
                };
                let stage = rewriter.stage();
                let L::Function { body: source, .. } = *g.expect_info(stage).definition() else {
                    panic!("`@g` is a function");
                };
                let [_, x, ..] = PreOrder::schedule(stage, g)[..] else {
                    panic!("`@g` has a loop");
                };
                let [_, stmt, ..] = PreOrder::schedule(stage, f)[..] else {
                    panic!("`@f` has an add");
                };
                let [_, anchor] = PreOrder::schedule(stage, h)[..] else {
                    panic!("`@h` has a ret");
                };
                p = Some(stmt);

                let mut rules = RuleSet::<L>::build(|_| Vec::<PatternRule<L>>::new()).unwrap();
                rules.add_statement_rule(NativeRule::new("splice_in_then_nest", move |_| {
                    SpliceInThenNest { source, x }
                }));
                rules.add_statement_rule(NativeRule::new("move_loop_away", move |_| {
                    MoveLoopAway { x, anchor }
                }));
                let counting = Rc::clone(&visits);
                rules.add_statement_rule(NativeRule::new("count_visits", move |_| {
                    CountVisits(Rc::clone(&counting))
                }));
                RewriteDriver::new(&rules).run_at(rewriter, f)
            })
            .expect("the pass succeeds");

        let p = p.expect("the pass ran");
        assert_eq!(visits.borrow().get(&p), None);
    }

    /// `@f` computes `%r`, `%t` and `%q` in that order; `@g`'s body holds a
    /// loop `X`; `@h` returns its argument.
    const THREE_STATEMENTS_AND_A_LOOP: &str = "stage @arith fn @f(i64, i64) -> i64;
stage @arith fn @g(i64, i64, i64) -> i64;
stage @arith fn @h(i64) -> i64;
specialize @arith fn @f(i64, i64) -> i64 cfg {
  ^entry(%a: i64, %b: i64) {
    %r = add %a, %b -> i64;
    %t = sub %a, %b -> i64;
    %q = add %b, %a -> i64;
    ret %a;
  }
}
specialize @arith fn @g(i64, i64, i64) -> i64 cfg {
  ^g_entry(%lo: i64, %hi: i64, %s: i64) {
    %x = for %lo..%hi step %s iter_args() do block ^x_body(%i: i64) {
      yield %i;
    } -> i64;
    ret %x;
  }
}
specialize @arith fn @h(i64) -> i64 cfg {
  ^h_entry(%c: i64) {
    ret %c;
  }
}
";

    /// At `trigger`, moves the blocks of `source` after `trigger`'s block,
    /// then `moved` to the end of `x`'s body, if `source` has blocks.
    struct SpliceInThenNestAnother {
        trigger: Statement,
        source: CFG,
        x: Statement,
        moved: Statement,
    }

    impl StatementRule<L> for SpliceInThenNestAnother {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            if stmt != self.trigger || self.source.blocks(stage).next().is_none() {
                return Ok(WalkResult::Advance);
            }
            let Some(StatementParent::Block(block)) = *stmt.parent(stage) else {
                return Ok(WalkResult::Advance);
            };
            let L::Scf(StructuredControlFlow::For(for_stmt)) =
                self.x.expect_info(stage).definition()
            else {
                panic!("`x` is a loop");
            };
            let yield_stmt = for_stmt.body().terminator(stage).expect("`x` has a yield");
            rewriter.splice_cfg_after(self.source, block)?;
            rewriter.move_before(self.moved, yield_stmt)?;
            Ok(WalkResult::Advance)
        }
    }

    /// At `trigger`, moves `x` in front of `anchor`, unless `x` is in
    /// `anchor`'s block already.
    struct MoveLoopAwayAt {
        trigger: Statement,
        x: Statement,
        anchor: Statement,
    }

    impl StatementRule<L> for MoveLoopAwayAt {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            if stmt == self.trigger && self.x.parent(stage) != self.anchor.parent(stage) {
                rewriter.move_before(self.x, self.anchor)?;
            }
            Ok(WalkResult::Advance)
        }
    }

    /// Visiting `%r` splices `@g`'s blocks into the root `@f` and moves
    /// `%q`, still queued, into the loop `X` they hold. Visiting `%t` then
    /// moves `X` into `@h`, taking `%q` with it. The splice records no move
    /// for `X` itself, yet moving `X` took `%q` out: when `%q`'s turn comes,
    /// no rule is handed it.
    #[test]
    fn run_at_skips_a_queued_statement_moved_out_with_a_spliced_in_loop() {
        let visits: Rc<RefCell<HashMap<Statement, usize>>> = Rc::default();
        let mut program: Program<StageInfo<L>> = Program::new();
        program
            .parse(THREE_STATEMENTS_AND_A_LOOP)
            .expect("the program parses");
        let stage = program.stage_by_name("arith").expect("the stage exists");
        let mut q = None;
        program
            .run_pass(stage, |rewriter| {
                let [f, g, h] = rewriter
                    .stage()
                    .staged_function_arena()
                    .iter()
                    .flat_map(|function| function.specializations())
                    .map(|specialization| *specialization.definition())
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("the program has three functions");
                };
                let stage = rewriter.stage();
                let L::Function { body: source, .. } = *g.expect_info(stage).definition() else {
                    panic!("`@g` is a function");
                };
                let [_, x, ..] = PreOrder::schedule(stage, g)[..] else {
                    panic!("`@g` has a loop");
                };
                let [_, r, t, moved, ..] = PreOrder::schedule(stage, f)[..] else {
                    panic!("`@f` has three statements before its ret");
                };
                let [_, anchor] = PreOrder::schedule(stage, h)[..] else {
                    panic!("`@h` has a ret");
                };
                q = Some(moved);

                let mut rules = RuleSet::<L>::build(|_| Vec::<PatternRule<L>>::new()).unwrap();
                rules.add_statement_rule(NativeRule::new(
                    "splice_in_then_nest_another",
                    move |_| SpliceInThenNestAnother {
                        trigger: r,
                        source,
                        x,
                        moved,
                    },
                ));
                rules.add_statement_rule(NativeRule::new("move_loop_away_at", move |_| {
                    MoveLoopAwayAt {
                        trigger: t,
                        x,
                        anchor,
                    }
                }));
                let counting = Rc::clone(&visits);
                rules.add_statement_rule(NativeRule::new("count_visits", move |_| {
                    CountVisits(Rc::clone(&counting))
                }));
                RewriteDriver::new(&rules).run_at(rewriter, f)
            })
            .expect("the pass succeeds");

        let q = q.expect("the pass ran");
        assert_eq!(visits.borrow().get(&q), None);
    }
}

/// Native rules that build statements with bodies by creating, copying or
/// replacing: the statements in those bodies are visited in the sweep that
/// builds them, unless they are built outside the root.
mod built_bodies {
    use std::cell::Cell;

    use kirin_arith::ArithType;
    use kirin_ir::{IRMap, InsertionPoint};
    use kirin_scf::{If, StructuredControlFlow, Yield};
    use kirin_test_languages::ScfFunctionLanguage as L;

    use super::*;

    /// A loop whose body computes `%p` before its `yield`.
    const LOOP: &str = "stage @arith fn @f(i64, i64, i64) -> i64;
specialize @arith fn @f(i64, i64, i64) -> i64 cfg {
  ^entry(%lo: i64, %hi: i64, %s: i64) {
    %r = for %lo..%hi step %s iter_args() do block ^body(%i: i64) {
      %p = add %lo, %hi -> i64;
      yield %i;
    } -> i64;
    ret %r;
  }
}
";

    /// Builds `if cond then { %a = add cond, cond; yield %a } else { yield
    /// cond }` at `at`, its arms filled before the `if` is created, as
    /// `new_block` documents. Returns the `if` and the statements of its arms.
    fn build_if(
        rewriter: &mut Rewriter<'_, L>,
        at: InsertionPoint,
        cond: SSAValue,
    ) -> Result<Vec<Statement>, RewriteError> {
        let then_body = rewriter.new_block([]);
        let a = rewriter.new_result(ArithType::I64);
        let add = rewriter.create(
            InsertionPoint::BeforeTerminator(then_body),
            Arith::new_add(cond, cond, a).into(),
        )?;
        let then_yield = rewriter.create(
            InsertionPoint::Terminator(then_body),
            L::Scf(StructuredControlFlow::Yield(Yield::new_yield(vec![
                a.into(),
            ]))),
        )?;
        let else_body = rewriter.new_block([]);
        let else_yield = rewriter.create(
            InsertionPoint::Terminator(else_body),
            L::Scf(StructuredControlFlow::Yield(Yield::new_yield(vec![cond]))),
        )?;
        let result = rewriter.new_result(ArithType::I64);
        let r#if = rewriter.create(
            at,
            L::Scf(StructuredControlFlow::If(If::new_if(
                cond,
                then_body,
                else_body,
                vec![result],
            ))),
        )?;
        Ok(vec![r#if, add, then_yield, else_yield])
    }

    /// The statements of `stmt`'s bodies, at any depth, and `stmt`.
    fn tree(stage: &StageInfo<L>, stmt: Statement) -> Vec<Statement> {
        PreOrder::schedule(stage, stmt)
    }

    /// Run `rule`, then [`CountVisits`], over `source` from the root
    /// `pick_root` chooses among the statements under the function, in
    /// pre-order, the function first: the visits of each sweep.
    fn run_native<R: StatementRule<L> + Clone + 'static>(
        source: &str,
        rule: R,
        pick_root: impl FnOnce(&StageInfo<L>, &[Statement]) -> Statement,
    ) -> Vec<HashMap<Statement, usize>> {
        let visits: Visits = Rc::default();
        let mut rules = RuleSet::<L>::build(|_| Vec::<PatternRule<L>>::new()).unwrap();
        rules.add_statement_rule(NativeRule::new("build", move |_| rule.clone()));
        let counting = Rc::clone(&visits);
        rules.add_statement_rule(NativeRule::new("count_visits", move |_| {
            CountVisits::new(&counting)
        }));
        let driver = RewriteDriver::new(&rules);

        let mut program: Program<StageInfo<L>> = Program::new();
        program.parse(source).expect("the program parses");
        let stage = program.stage_by_name("arith").expect("the stage exists");
        program
            .run_pass(stage, |rewriter| {
                let function = rewriter
                    .stage()
                    .staged_function_arena()
                    .iter()
                    .flat_map(|function| function.specializations())
                    .map(|specialization| *specialization.definition())
                    .next()
                    .expect("the program has a function");
                let stmts = PreOrder::schedule(rewriter.stage(), function);
                let root = pick_root(rewriter.stage(), &stmts);
                driver.run_at(rewriter, root)
            })
            .expect("the pass succeeds");
        visits.take()
    }

    /// The statements a rule built, shared with the test, and whether it has
    /// fired, so it fires once.
    #[derive(Clone, Default)]
    struct Built {
        fired: Rc<Cell<bool>>,
        inside: Rc<RefCell<Vec<Statement>>>,
        outside: Rc<RefCell<Vec<Statement>>>,
    }

    impl Built {
        /// Whether this is the first call: the rule fires only then.
        fn first(&self) -> bool {
            !self.fired.replace(true)
        }
    }

    /// At the loop, builds an `if` with bodies before the loop and another
    /// in the loop's body, before `%p`. Both are dummies: nothing reads
    /// their results.
    #[derive(Clone)]
    struct IfBesideAndInLoop(Built);

    impl StatementRule<L> for IfBesideAndInLoop {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            let L::Scf(StructuredControlFlow::For(for_stmt)) = stmt.expect_info(stage).definition()
            else {
                return Ok(WalkResult::Advance);
            };
            if !self.0.first() {
                return Ok(WalkResult::Advance);
            }
            let p = for_stmt
                .body()
                .statements(stage)
                .next()
                .expect("the loop body holds `%p`");
            let lo = *stmt
                .expect_info(stage)
                .definition()
                .arguments()
                .next()
                .expect("the loop has a lower bound");
            let outside = build_if(rewriter, InsertionPoint::Before(stmt), lo)?;
            let inside = build_if(rewriter, InsertionPoint::Before(p), lo)?;
            *self.0.outside.borrow_mut() = outside;
            *self.0.inside.borrow_mut() = inside;
            Ok(WalkResult::Advance)
        }
    }

    /// One visit of the root loop builds code with bodies both outside the
    /// root and in it. The code in it is visited in that sweep; the code
    /// outside, never. The outside arms hold two statements, so the second
    /// is found outside through the first's walk.
    #[test]
    fn run_at_visits_built_bodies_in_its_root_and_not_those_outside_it() {
        let built = Built::default();
        let visits = run_native(LOOP, IfBesideAndInLoop(built.clone()), |_, stmts| {
            let [_, for_stmt, ..] = stmts[..] else {
                panic!("the function has a loop");
            };
            for_stmt
        });
        for stmt in built.inside.borrow().iter() {
            assert_eq!(visits[0].get(stmt), Some(&1), "{stmt:?}");
        }
        for stmt in built.outside.borrow().iter() {
            assert!(
                visits.iter().all(|sweep| !sweep.contains_key(stmt)),
                "{stmt:?}"
            );
        }
    }

    /// At the loop, inserts a copy of it before it.
    #[derive(Clone)]
    struct CopyLoop(Built);

    impl StatementRule<L> for CopyLoop {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            if !matches!(
                stmt.expect_info(stage).definition(),
                L::Scf(StructuredControlFlow::For(_))
            ) || !self.0.first()
            {
                return Ok(WalkResult::Advance);
            }
            let copy = rewriter.clone_statement(stmt, &mut IRMap::default())?;
            rewriter.insert(InsertionPoint::Before(stmt), copy)?;
            *self.0.inside.borrow_mut() = tree(rewriter.stage(), copy);
            Ok(WalkResult::Advance)
        }
    }

    /// A copy of a statement with a body, inserted under the root: the
    /// statements of the copy's body are visited in the sweep that copies
    /// it.
    #[test]
    fn statements_in_an_inserted_copy_are_visited_in_the_sweep_that_copies_it() {
        let built = Built::default();
        let visits = run_native(LOOP, CopyLoop(built.clone()), |_, stmts| stmts[0]);
        let copied = built.inside.borrow();
        assert_eq!(copied.len(), 3, "the copy, its `add` and its `yield`");
        for stmt in copied.iter() {
            assert_eq!(visits[0].get(stmt), Some(&1), "{stmt:?}");
        }
    }

    /// At an `add`, replaces it with an `if` whose then arm holds another
    /// `if`, built by [`build_if`], so that arm's statements are created
    /// before the inner `if` that owns them.
    #[derive(Clone)]
    struct AddToNestedIf(Built);

    impl StatementRule<L> for AddToNestedIf {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            stmt: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let L::Arith(Arith::Add { lhs, result, .. }) =
                *stmt.expect_info(rewriter.stage()).definition()
            else {
                return Ok(WalkResult::Advance);
            };
            if !self.0.first() {
                return Ok(WalkResult::Advance);
            }
            let then_body = rewriter.new_block([]);
            let mut inside = build_if(rewriter, InsertionPoint::BeforeTerminator(then_body), lhs)?;
            inside.push(rewriter.create(
                InsertionPoint::Terminator(then_body),
                L::Scf(StructuredControlFlow::Yield(Yield::new_yield(vec![lhs]))),
            )?);
            let else_body = rewriter.new_block([]);
            inside.push(rewriter.create(
                InsertionPoint::Terminator(else_body),
                L::Scf(StructuredControlFlow::Yield(Yield::new_yield(vec![lhs]))),
            )?);
            rewriter.replace_statement(
                stmt,
                L::Scf(StructuredControlFlow::If(If::new_if(
                    lhs,
                    then_body,
                    else_body,
                    vec![result],
                ))),
            )?;
            *self.0.inside.borrow_mut() = inside;
            Ok(WalkResult::Advance)
        }
    }

    /// A statement replaced by one with bodies, holding a body filled before
    /// its owner was created: the statements of every body are visited in
    /// the sweep that replaces it.
    #[test]
    fn statements_in_the_bodies_of_a_replacement_are_visited_in_the_sweep_that_replaces() {
        let built = Built::default();
        let visits = run_native(ADD, AddToNestedIf(built.clone()), |_, stmts| stmts[0]);
        for stmt in built.inside.borrow().iter() {
            assert_eq!(visits[0].get(stmt), Some(&1), "{stmt:?}");
        }
    }

    /// A function whose entry holds a loop, `%z`, and the root: an `if` whose
    /// then arm computes `%k`. The loop's body holds another `if`.
    const LOOP_BESIDE_IF: &str = "stage @arith fn @f(i64) -> i64;
specialize @arith fn @f(i64) -> i64 cfg {
  ^entry(%x: i64) {
    %r = for %x..%x step %x iter_args() do block ^body(%i: i64) {
      %n = if %x then block ^n_then {
        yield %x;
      } else block ^n_else {
        yield %x;
      } -> i64;
      yield %i;
    } -> i64;
    %z = add %x, %x -> i64;
    %a = if %x then block ^a_then {
      %k = add %x, %x -> i64;
      yield %k;
    } else block ^a_else {
      yield %x;
    } -> i64;
    ret %a;
  }
}
";

    /// At `%k`, moves `%z` into the then arm of the `if` in the loop's body,
    /// then moves the loop in front of `%k`, into the root.
    #[derive(Clone)]
    struct MoveIntoLoopThenLoopIntoRoot(Built);

    impl StatementRule<L> for MoveIntoLoopThenLoopIntoRoot {
        fn apply(
            &mut self,
            rewriter: &mut Rewriter<'_, L>,
            k: Statement,
        ) -> Result<WalkResult, RewriteError> {
            let stage = rewriter.stage();
            let is_add_in_if = matches!(
                k.expect_info(stage).definition(),
                L::Arith(Arith::Add { .. })
            ) && k.owner(stage).is_some_and(|owner| {
                matches!(
                    owner.expect_info(stage).definition(),
                    L::Scf(StructuredControlFlow::If(_))
                )
            });
            if !is_add_in_if || !self.0.first() {
                return Ok(WalkResult::Advance);
            }
            let root = k.owner(stage).expect("`%k` is in the root");
            let Some(StatementParent::Block(entry)) = *root.parent(stage) else {
                panic!("the root is in the entry block");
            };
            let [for_stmt, z, ..] = entry.statements(stage).collect::<Vec<_>>()[..] else {
                panic!("the entry holds the loop and `%z`");
            };
            let L::Scf(StructuredControlFlow::For(r#for)) =
                for_stmt.expect_info(stage).definition()
            else {
                panic!("the entry starts with the loop");
            };
            let n = r#for
                .body()
                .statements(stage)
                .next()
                .expect("the loop body holds `%n`");
            let L::Scf(StructuredControlFlow::If(n_if)) = n.expect_info(stage).definition() else {
                panic!("the loop body starts with `%n`");
            };
            let n_yield = n_if
                .then_block()
                .terminator(stage)
                .expect("`%n`'s then arm ends in a `yield`");
            rewriter.move_before(z, n_yield)?;
            rewriter.move_before(for_stmt, k)?;
            *self.0.inside.borrow_mut() = vec![for_stmt];
            Ok(WalkResult::Advance)
        }
    }

    /// One visit moves `%z` into a body nested in the loop, then the loop
    /// into the root. The walk up from `%z` counts the loop before the
    /// loop's own placement is handled, and the loop is still visited in
    /// that sweep.
    #[test]
    fn a_loop_counted_on_the_walk_up_from_a_moved_statement_is_visited_when_placed() {
        let built = Built::default();
        let visits = run_native(
            LOOP_BESIDE_IF,
            MoveIntoLoopThenLoopIntoRoot(built.clone()),
            |stage, stmts| {
                let function = stmts[0];
                *stmts
                    .iter()
                    .find(|stmt| {
                        stmt.owner(stage) == Some(function)
                            && matches!(
                                stmt.expect_info(stage).definition(),
                                L::Scf(StructuredControlFlow::If(_))
                            )
                    })
                    .expect("the function holds the root `if`")
            },
        );
        let moved = built.inside.borrow();
        assert_eq!(moved.len(), 1, "the rule fired");
        assert_eq!(visits[0].get(&moved[0]), Some(&1));
    }
}
