mod common;

use common::{Fixture, TestCon, int, ty, types};
use kirin_ir::Id;
use kirin_types::{BaseKind, BoolStaticCon, IntKind, IntStaticCon, StaticTerm};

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
    let eq = f.bool_con(
        BoolStaticCon::Equal(BaseKind::Index(IntKind)),
        vec![a2, sum],
    );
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
    let pair = f.types(vec![token, token]);
    assert_eq!(f.show(pair, 1), "[token, token]");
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
fn close_binds_the_first_variable_outermost() {
    let mut f = Fixture::new();
    // ≥(x, y) closed over (x, y) is ≥(Bound(1), Bound(0)), as the signature
    // quantifiers (x, y) would bind it
    let (x, y) = (
        f.statics.fresh_var(int(), Some("x".into())),
        f.statics.fresh_var(int(), Some("y".into())),
    );
    let (fx, fy) = (f.term(StaticTerm::Free(x)), f.term(StaticTerm::Free(y)));
    let geq = f.int_con(IntStaticCon::Geq, vec![fx, fy]);

    let closed = f.statics.close(geq, &[x, y]);
    let (outer, inner) = (f.bound(1), f.bound(0));
    let expected = f.int_con(IntStaticCon::Geq, vec![outer, inner]);
    assert!(f.statics.term_eq(closed, expected));

    let reopened = f.statics.instantiate(closed, &[fx, fy]);
    assert!(f.statics.term_eq(reopened, geq));
}

#[test]
fn close_moves_outer_bound_variables_out() {
    let mut f = Fixture::new();
    // ∀m: int. ≥(m + n, Bound(1)), with n free and Bound(1) referring past
    // the ∀. Closed over (n, o), n becomes Bound(2) under the ∀, and the
    // two new binders sit between Bound(1) and its own binder: Bound(3).
    let (n, o) = (
        f.statics.fresh_var(int(), Some("n".into())),
        f.statics.fresh_var(int(), Some("o".into())),
    );
    let (m, outer, fn_, fo) = (
        f.bound(0),
        f.bound(1),
        f.term(StaticTerm::Free(n)),
        f.term(StaticTerm::Free(o)),
    );
    let sum = f.int_con(IntStaticCon::Add, vec![m, fn_]);
    let geq = f.int_con(IntStaticCon::Geq, vec![sum, outer]);
    let forall = f.term(StaticTerm::Forall(int(), geq));

    let closed = f.statics.close(forall, &[n, o]);
    let (m, closed_n, moved) = (f.bound(0), f.bound(2), f.bound(3));
    let sum = f.int_con(IntStaticCon::Add, vec![m, closed_n]);
    let geq = f.int_con(IntStaticCon::Geq, vec![sum, moved]);
    let expected = f.term(StaticTerm::Forall(int(), geq));
    assert!(f.statics.term_eq(closed, expected));

    let reopened = f.statics.instantiate(closed, &[fn_, fo]);
    assert!(f.statics.term_eq(reopened, forall));
}

#[test]
fn close_over_no_variables_shares_the_term() {
    let mut f = Fixture::new();
    let outer = f.bound(0);
    assert_eq!(f.statics.close(outer, &[]), outer);
}

#[test]
fn substitute_replaces_only_the_given_variables() {
    let mut f = Fixture::new();
    // ∀m: int. ≥(m, x + y) with x ↦ 5: the binder and y are untouched
    let (x, y) = (
        f.statics.fresh_var(int(), Some("x".into())),
        f.statics.fresh_var(int(), Some("y".into())),
    );
    let (fx, fy, m, five) = (
        f.term(StaticTerm::Free(x)),
        f.term(StaticTerm::Free(y)),
        f.bound(0),
        f.lit(5),
    );
    let sum = f.int_con(IntStaticCon::Add, vec![fx, fy]);
    let geq = f.int_con(IntStaticCon::Geq, vec![m, sum]);
    let forall = f.term(StaticTerm::Forall(int(), geq));

    let substituted = f
        .statics
        .substitute(forall, &|var| (var == x).then_some(five));
    assert_eq!(
        f.statics.display(substituted, 0).to_string(),
        "∀a0: int. ≥(a0, +(5, y))"
    );

    // a term without the replaced variable is shared
    assert_eq!(
        f.statics.substitute(fy, &|var| (var == x).then_some(five)),
        fy
    );
}

#[test]
#[should_panic(expected = "locally closed replacements")]
fn substitute_rejects_an_open_replacement() {
    let mut f = Fixture::new();
    let var = f.statics.fresh_var(int(), Some("n".into()));
    let (n, open) = (f.term(StaticTerm::Free(var)), f.bound(0));
    let geq = f.int_con(IntStaticCon::Geq, vec![open, n]);
    let forall = f.term(StaticTerm::Forall(int(), geq));
    // in place of `n`, the replacement would refer to the inner binder
    f.statics
        .substitute(forall, &|x| (x == var).then_some(open));
}

#[test]
fn free_vars_lists_each_variable_once_in_order_of_occurrence() {
    let mut f = Fixture::new();
    // Fn([int(y)], [int(x + y)]) under a ∀: y, then x
    let (x, y) = (
        f.statics.fresh_var(int(), None),
        f.statics.fresh_var(int(), None),
    );
    let (fx, fy, m) = (
        f.term(StaticTerm::Free(x)),
        f.term(StaticTerm::Free(y)),
        f.bound(0),
    );
    let int_y = f.int_con(IntStaticCon::IntOf, vec![fy]);
    let sum = f.int_con(IntStaticCon::Add, vec![fx, fy]);
    let sum = f.int_con(IntStaticCon::Add, vec![sum, m]);
    let int_sum = f.int_con(IntStaticCon::IntOf, vec![sum]);
    let (args, results) = (f.types(vec![int_y]), f.types(vec![int_sum]));
    let fun = f.fun(args, results);
    let forall = f.term(StaticTerm::Forall(int(), fun));

    // `IndexSet` equality ignores order, so compare as a `Vec`
    let in_order: Vec<_> = f.statics.free_vars(forall).into_iter().collect();
    assert_eq!(in_order, vec![y, x]);
    assert!(f.statics.free_vars(m).is_empty());
}

#[test]
fn instantiate_replaces_a_list_variable_whole() {
    let mut f = Fixture::new();
    let (s, tau, five, token) = (f.bound(1), f.bound(0), f.lit(5), f.token());
    let int_s = f.int_con(IntStaticCon::IntOf, vec![s]);
    let args = f.types(vec![int_s]);
    let fun_ty = f.fun(args, tau);
    // under the quantifiers (a0: int, a1: [type])
    assert_eq!(f.show(fun_ty, 2), "Fn([int(a0)], a1)");

    let unit = f.unit();
    let two = f.types(vec![token, unit]);
    let instantiated = f.statics.instantiate(fun_ty, &[five, two]);
    assert_eq!(f.show(instantiated, 0), "Fn([int(5)], [token, unit])");
    let int_five = f.int_con(IntStaticCon::IntOf, vec![five]);
    let expected_args = f.types(vec![int_five]);
    let expected = f.fun(expected_args, two);
    assert!(f.statics.term_eq(instantiated, expected));
    assert_eq!(f.check(instantiated), Ok(ty()));

    // the empty list
    let none = f.types(vec![]);
    let no_results = f.statics.instantiate(fun_ty, &[five, none]);
    assert_eq!(f.show(no_results, 0), "Fn([int(5)], [])");
}

#[test]
fn close_then_instantiate_gives_back_a_term_with_a_list_variable() {
    let mut f = Fixture::new();
    let var = f.statics.fresh_var(types(), Some("ts".into()));
    let (ts, token) = (f.term(StaticTerm::Free(var)), f.token());
    let tuple = f.term(StaticTerm::Constructor(TestCon::Tuple, vec![ts]));
    let pair = f.tuple(vec![tuple, token]);
    assert_eq!(f.show(pair, 0), "Tuple([Tuple(ts), token])");

    let closed = f.statics.close(pair, &[var]);
    assert_eq!(f.show(closed, 1), "Tuple([Tuple(a0), token])");
    let forall = f.term(StaticTerm::Forall(types(), closed));
    assert_eq!(f.check(forall), Ok(ty()));

    let reopened = f.statics.instantiate(closed, &[ts]);
    assert_eq!(f.show(reopened, 0), "Tuple([Tuple(ts), token])");
    assert!(f.statics.term_eq(reopened, pair));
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
    let pair = f.tuple(vec![a0, a0]);
    let pairs = f.tuple(vec![pair, pair]);
    assert_eq!(
        f.show(pairs, 1),
        "Tuple([Tuple([a0, a0]), Tuple([a0, a0])])"
    );

    let before = f.token();
    let mapped = f.statics.instantiate(pairs, &[token]);
    let after = f.token();
    assert_eq!(
        f.show(mapped, 0),
        "Tuple([Tuple([token, token]), Tuple([token, token])])"
    );

    // a new `Tuple` and a new list for `pairs`, and only once for the `pair`
    // it contains twice
    assert_eq!(Id::from(after).raw() - Id::from(before).raw() - 1, 4);
    let StaticTerm::Constructor(TestCon::Tuple, args) = f.statics.term(mapped) else {
        panic!("expected a tuple");
    };
    let StaticTerm::Seq(_, children) = f.statics.term(args[0]) else {
        panic!("expected a list");
    };
    assert_eq!(children[0], children[1]);
}

#[test]
fn instantiate_maps_a_shared_node_at_each_binder_depth() {
    let mut f = Fixture::new();
    // the same node is `a0` outside the quantifier and `a1` inside it
    let (bound, token) = (f.bound(0), f.token());
    let quantified = f.term(StaticTerm::Forall(ty(), bound));
    let pair = f.types(vec![bound, quantified]);
    assert_eq!(f.show(pair, 1), "[a0, (∀a1: type. a1)]");

    let mapped = f.statics.instantiate(pair, &[token]);
    assert_eq!(f.show(mapped, 0), "[token, (∀a0: type. a0)]");
    // the quantifier has nothing to replace, so it is shared
    assert_eq!(
        f.statics.term(mapped),
        &StaticTerm::Seq(BaseKind::Type, vec![token, quantified])
    );
}

#[test]
fn instantiate_replaces_a_bare_list_variable_with_the_list() {
    let mut f = Fixture::new();
    let (tau, token) = (f.bound(0), f.token());
    let list = f.types(vec![token, token]);
    assert_eq!(f.statics.instantiate(tau, &[list]), list);
}

#[test]
fn instantiate_replaces_list_variables_under_inner_binders() {
    let mut f = Fixture::new();
    let (i, tau, token) = (f.bound(0), f.bound(1), f.token());
    let int_i = f.int_con(IntStaticCon::IntOf, vec![i]);
    let args = f.types(vec![int_i]);
    let body = f.fun(args, tau);
    let forall = f.term(StaticTerm::Forall(int(), body));
    // `a0` is the list variable, bound outside the quantifier
    assert_eq!(f.show(forall, 1), "∀a1: int. Fn([int(a1)], a0)");

    let carried = f.types(vec![token]);
    let instantiated = f.statics.instantiate(forall, &[carried]);
    assert_eq!(f.show(instantiated, 0), "∀a0: int. Fn([int(a0)], [token])");
    assert_eq!(f.check(instantiated), Ok(ty()));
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

    assert_eq!(
        f.statics.free_vars(open).into_iter().collect::<Vec<_>>(),
        [var]
    );
    let five = f.lit(5);
    let substituted = f.statics.substitute(open, &|x| (x == var).then_some(five));
    assert!(f.statics.free_vars(substituted).is_empty());
}
