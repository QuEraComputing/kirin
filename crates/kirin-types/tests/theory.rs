mod common;

use common::{Fixture, Liar, int};
use kirin_types::{
    BaseSort, BaseTheory, Goal, IntSort, IntStaticCon, Sequent, SortError, StaticTerm,
    StaticTermId, Statics, Theory, Verdict,
};

/// What `BaseTheory` answers to `hypotheses ⊢ goal`.
fn decide(f: &mut Fixture, hypotheses: &[StaticTermId], goal: Goal) -> Verdict {
    BaseTheory
        .decide(&mut f.statics, &Sequent { hypotheses, goal })
        .expect("the terms are well sorted")
}

/// `≥(a, b)`
fn geq(f: &mut Fixture, a: StaticTermId, b: StaticTermId) -> StaticTermId {
    f.int_con(IntStaticCon::Geq, vec![a, b])
}

/// `+(a, b)`
fn add(f: &mut Fixture, a: StaticTermId, b: StaticTermId) -> StaticTermId {
    f.int_con(IntStaticCon::Add, vec![a, b])
}

#[test]
fn a_goal_that_folds_to_a_literal_is_decided() {
    let mut f = Fixture::new();
    let (zero, one, two, three) = (f.lit(0), f.lit(1), f.lit(2), f.lit(3));

    // ≥(+(2, 3), 3) folds to `true`
    let sum = add(&mut f, two, three);
    let holds = geq(&mut f, sum, three);
    assert_eq!(decide(&mut f, &[], Goal::Prove(holds)), Verdict::Valid);

    // ≥(0, 1) folds to `false`: `pred` on `constant 0`
    let fails = geq(&mut f, zero, one);
    assert_eq!(decide(&mut f, &[], Goal::Prove(fails)), Verdict::Unsat);
}

#[test]
fn a_free_variable_leaves_the_goal_open() {
    let mut f = Fixture::new();
    let (n, one) = (f.free(int()), f.lit(1));
    let goal = geq(&mut f, n, one);
    assert_eq!(decide(&mut f, &[], Goal::Prove(goal)), Verdict::Open);
}

#[test]
fn a_goal_that_is_a_hypothesis_is_valid() {
    let mut f = Fixture::new();
    let (n, zero, one) = (f.free(int()), f.lit(0), f.lit(1));

    // the same proposition, built twice: matched by `term_eq`, not by id
    let hyp = geq(&mut f, n, one);
    let goal = geq(&mut f, n, one);
    assert_ne!(hyp, goal);
    assert_eq!(decide(&mut f, &[hyp], Goal::Prove(goal)), Verdict::Valid);

    // the hypothesis is folded before matching: ≥(n, +(0, 1)) is ≥(n, 1)
    let sum = add(&mut f, zero, one);
    let unfolded = geq(&mut f, n, sum);
    assert_eq!(
        decide(&mut f, &[unfolded], Goal::Prove(goal)),
        Verdict::Valid
    );
}

#[test]
fn inconsistent_hypotheses_prove_anything() {
    let mut f = Fixture::new();
    let (n, zero, one, five) = (f.free(int()), f.lit(0), f.lit(1), f.lit(5));
    let never = geq(&mut f, zero, one);
    let goal = geq(&mut f, n, five);
    assert_eq!(decide(&mut f, &[never], Goal::Prove(goal)), Verdict::Valid);
}

#[test]
fn unsat_needs_hypotheses_known_to_be_satisfiable() {
    let mut f = Fixture::new();
    let (n, zero, one) = (f.free(int()), f.lit(0), f.lit(1));
    let fails = geq(&mut f, zero, one);

    // `≥(n, 1)` may be unsatisfiable for all the theory knows
    let unknown = geq(&mut f, n, one);
    assert_eq!(
        decide(&mut f, &[unknown], Goal::Prove(fails)),
        Verdict::Open
    );

    // a hypothesis that folds to `true` is satisfiable
    let yes = f.bool_lit(true);
    assert_eq!(decide(&mut f, &[yes], Goal::Prove(fails)), Verdict::Unsat);
}

#[test]
fn equations_are_decided_by_folding_and_comparing() {
    let mut f = Fixture::new();
    let (n, one, two) = (f.free(int()), f.lit(1), f.lit(2));

    // +(1, 1) = 2 folds to equal literals
    let sum = add(&mut f, one, one);
    assert_eq!(decide(&mut f, &[], Goal::Equal(sum, two)), Verdict::Valid);
    // n = n, by `term_eq`
    assert_eq!(decide(&mut f, &[], Goal::Equal(n, n)), Verdict::Valid);
    // 1 = 2: distinct literals
    assert_eq!(decide(&mut f, &[], Goal::Equal(one, two)), Verdict::Unsat);
    // n = 2: the theory cannot tell
    assert_eq!(decide(&mut f, &[], Goal::Equal(n, two)), Verdict::Open);
}

#[test]
fn the_base_theory_solves_for_no_variable() {
    let mut f = Fixture::new();
    let var = f.statics.fresh_var(int(), None);
    let (x, ten) = (f.term(StaticTerm::Free(var)), f.lit(10));
    assert_eq!(BaseTheory.solve_for_var(&mut f.statics, var, x, ten), None);
}

#[test]
fn a_reduce_error_is_reported_not_answered() {
    let mut statics = Statics::<IntSort, Liar>::default();
    let liar = statics.alloc(StaticTerm::Constructor(Liar, vec![]));
    let sequent = Sequent {
        hypotheses: &[],
        goal: Goal::Equal(liar, liar),
    };
    assert!(matches!(
        BaseTheory.decide(&mut statics, &sequent),
        Err(SortError::EvalSort {
            expected: BaseSort::Index(IntSort),
            found: BaseSort::Bool,
            ..
        })
    ));
}

#[test]
fn a_theory_can_be_used_as_a_trait_object() {
    let theory: &dyn Theory<IntSort, common::TestCon> = &BaseTheory;
    let mut f = Fixture::new();
    let yes = f.bool_lit(true);
    let sequent = Sequent {
        hypotheses: &[],
        goal: Goal::Prove(yes),
    };
    assert_eq!(theory.decide(&mut f.statics, &sequent), Ok(Verdict::Valid));
}
