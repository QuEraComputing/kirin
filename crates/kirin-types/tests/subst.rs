mod common;

use common::{Fixture, int, ty};
use kirin_ir::Id;
use kirin_types::{BoolStaticCon, IntStaticCon, StaticTerm};

// `f.show(term, depth)` names the binders around `term` `a0` (outermost) to
// `a{depth - 1}`, and those inside it from `a{depth}` on. `instantiate` removes
// the innermost binders around the term and `close` adds some, so the depth
// changes by their number, and the names of the binders inside shift with it.

#[test]
fn instantiate_takes_arguments_outermost_first() {
    let mut f = Fixture::new();
    let (a0, a1, five, three) = (f.bound(1), f.bound(0), f.lit(5), f.lit(3));
    let geq = f.int_con(IntStaticCon::Geq, vec![a0, a1]);
    assert_eq!(f.show(geq, 2), "≥(a0, a1)");

    let instantiated = f.statics.instantiate(geq, &[five, three]);
    assert_eq!(f.show(instantiated, 0), "≥(5, 3)");
}

#[test]
fn instantiate_skips_inner_binders_and_lowers_outer_indices() {
    let mut f = Fixture::new();
    let n_var = f.statics.fresh_var(int(), Some("n".into()));
    let n = f.term(StaticTerm::Free(n_var));
    let (a2, a1, a0, token) = (f.bound(0), f.bound(1), f.bound(2), f.token());
    let sum = f.int_con(IntStaticCon::Add, vec![a1, a0]);
    let eq = f.bool_con(BoolStaticCon::Equal(int()), vec![a2, sum]);
    let guarded = f.term(StaticTerm::Guard(eq, token));
    let forall = f.term(StaticTerm::Forall(int(), guarded));
    assert_eq!(f.show(forall, 2), "∀a2: int. (=(a2, +(a1, a0)) ⊃ token)");

    // `n` replaces `a1`; the outer `a0` stays, and the inner `a2` is now `a1`
    let instantiated = f.statics.instantiate(forall, &[n]);
    assert_eq!(
        f.show(instantiated, 1),
        "∀a1: int. (=(a1, +(n, a0)) ⊃ token)"
    );
}

#[test]
fn instantiate_shares_terms_without_variables() {
    let mut f = Fixture::new();
    let (token, one) = (f.token(), f.lit(1));
    let pair = f.term(StaticTerm::Product(vec![token, token]));
    assert_eq!(f.show(pair, 1), "(token * token)");
    assert_eq!(f.statics.instantiate(pair, &[one]), pair);
    // without arguments, nothing changes even if the term is open
    let open = f.bound(0);
    assert_eq!(f.show(open, 1), "a0");
    assert_eq!(f.statics.instantiate(open, &[]), open);
}

#[test]
#[should_panic(expected = "locally closed arguments")]
fn instantiate_rejects_an_open_argument() {
    let mut f = Fixture::new();
    let (a0, open) = (f.bound(1), f.bound(0));
    let int_of = f.int_con(IntStaticCon::IntOf, vec![a0]);
    let forall = f.term(StaticTerm::Forall(int(), int_of));
    assert_eq!(f.show(forall, 1), "∀a1: int. int(a0)");
    // in place of `a0`, the argument would refer to the inner binder
    assert_eq!(f.show(open, 0), "?0");
    f.statics.instantiate(forall, &[open]);
}

#[test]
fn close_then_instantiate_gives_back_the_term() {
    let mut f = Fixture::new();
    let n_var = f.statics.fresh_var(int(), Some("n".into()));
    let p_var = f.statics.fresh_var(int(), Some("p".into()));
    let (n, p) = (
        f.term(StaticTerm::Free(n_var)),
        f.term(StaticTerm::Free(p_var)),
    );
    let (a1, a0) = (f.bound(0), f.bound(1));
    let sum = f.int_con(IntStaticCon::Add, vec![a1, a0]);
    let diff = f.int_con(IntStaticCon::Sub, vec![n, p]);
    let geq = f.int_con(IntStaticCon::Geq, vec![sum, diff]);
    let token = f.token();
    let guarded = f.term(StaticTerm::Guard(geq, token));
    let forall = f.term(StaticTerm::Forall(int(), guarded));
    assert_eq!(
        f.show(forall, 1),
        "∀a1: int. (≥(+(a1, a0), -(n, p)) ⊃ token)"
    );

    // `n` and `p` become `a1` and `a2`, so the inner `a1` is now `a3`
    let closed = f.statics.close(forall, &[n_var, p_var]);
    assert_eq!(
        f.show(closed, 3),
        "∀a3: int. (≥(+(a3, a0), -(a1, a2)) ⊃ token)"
    );
    assert!(!f.statics.mentions(closed, n_var));
    assert!(!f.statics.mentions(closed, p_var));

    // adding the three missing binders gives a well-kinded closed term
    let bind_p = f.term(StaticTerm::Exists(int(), closed));
    let bind_n = f.term(StaticTerm::Exists(int(), bind_p));
    let rebound = f.term(StaticTerm::Forall(int(), bind_n));
    assert_eq!(
        f.show(rebound, 0),
        "∀a0: int. (∃a1: int. (∃a2: int. (∀a3: int. (≥(+(a3, a0), -(a1, a2)) ⊃ token))))"
    );
    assert_eq!(f.check(rebound), Ok(ty()));

    let reopened = f.statics.instantiate(closed, &[n, p]);
    assert_eq!(
        f.show(reopened, 1),
        "∀a1: int. (≥(+(a1, a0), -(n, p)) ⊃ token)"
    );
    assert!(f.statics.term_eq(reopened, forall));
}

#[test]
#[should_panic(expected = "distinct variables")]
fn close_rejects_a_repeated_variable() {
    let mut f = Fixture::new();
    let var = f.statics.fresh_var(int(), None);
    let x = f.term(StaticTerm::Free(var));
    f.statics.close(x, &[var, var]);
}

#[test]
fn instantiate_preserves_sharing_and_allocates_one_node_per_changed_parent() {
    let mut f = Fixture::new();
    let (a0, token) = (f.bound(0), f.token());
    let pair = f.term(StaticTerm::Product(vec![a0, a0]));
    let pairs = f.term(StaticTerm::Product(vec![pair, pair]));
    assert_eq!(f.show(pairs, 1), "((a0 * a0) * (a0 * a0))");

    let before = f.token();
    let mapped = f.statics.instantiate(pairs, &[token]);
    let after = f.token();
    assert_eq!(f.show(mapped, 0), "((token * token) * (token * token))");

    // one new node for `pairs` and one for the `pair` it contains twice
    assert_eq!(Id::from(after).raw() - Id::from(before).raw() - 1, 2);
    let StaticTerm::Product(children) = f.statics.term(mapped) else {
        panic!("expected a product");
    };
    assert_eq!(children[0], children[1]);
}

#[test]
fn instantiate_maps_a_shared_node_at_each_binder_depth() {
    let mut f = Fixture::new();
    // the same node is `a0` outside the quantifier and `a1` inside it
    let (bound, token) = (f.bound(0), f.token());
    let quantified = f.term(StaticTerm::Forall(ty(), bound));
    let pair = f.term(StaticTerm::Product(vec![bound, quantified]));
    assert_eq!(f.show(pair, 1), "(a0 * (∀a1: type. a1))");

    let mapped = f.statics.instantiate(pair, &[token]);
    assert_eq!(f.show(mapped, 0), "(token * (∀a0: type. a0))");
    // the quantifier has nothing to replace, so it is shared
    assert_eq!(
        f.statics.term(mapped),
        &StaticTerm::Product(vec![token, quantified])
    );
}

#[test]
fn substitution_handles_deep_terms() {
    const LEVELS: usize = 100_000;
    let mut f = Fixture::new();
    let var = f.statics.fresh_var(int(), None);
    let n = f.term(StaticTerm::Free(var));
    let open = f.deep(n, LEVELS);

    let closed = f.statics.close(open, &[var]);
    assert_eq!(
        f.deep_leaf(closed),
        (LEVELS, LEVELS + 1, &StaticTerm::Bound(LEVELS))
    );
    let reopened = f.statics.instantiate(closed, &[n]);
    assert_eq!(
        f.deep_leaf(reopened),
        (LEVELS, LEVELS + 1, &StaticTerm::Free(var))
    );
    // nothing is left to replace, so the term is shared
    assert_eq!(f.statics.instantiate(reopened, &[n]), reopened);
}
