mod common;

use common::{Fixture, TestCon, boolean, int, ty, types};
use kirin_types::{BaseKind, IntKind, IntStaticCon, Kind, KindError, StaticTerm};

#[test]
fn free_variables_have_their_recorded_kind() {
    let mut f = Fixture::new();
    let (n, b) = (f.free(int()), f.free(boolean()));
    assert_eq!(f.check(n), Ok(int()));
    assert_eq!(f.check(b), Ok(boolean()));
}

#[test]
fn dangling_bound_variable_is_unbound() {
    let mut f = Fixture::new();
    let var = f.bound(0);
    assert_eq!(
        f.check(var),
        Err(KindError::UnboundVar {
            term: var,
            index: 0,
            depth: 0
        })
    );
}

#[test]
fn nested_quantifiers_number_binders_innermost_first() {
    let mut f = Fixture::new();
    // ∀(n: int). ∃(b: bool). b ⊃ ((n ≥ 0) ∧ token) — b is Var(0), n is Var(1)
    let (b, n, zero, token) = (f.bound(0), f.bound(1), f.lit(0), f.token());
    let nonneg = f.int_con(IntStaticCon::Geq, vec![n, zero]);
    let asserted = f.term(StaticTerm::Assert(nonneg, token));
    let guarded = f.term(StaticTerm::Guard(b, asserted));
    let exists = f.term(StaticTerm::Exists(boolean(), guarded));
    let forall = f.term(StaticTerm::Forall(int(), exists));
    assert_eq!(f.check(forall), Ok(ty()));
}

#[test]
fn swapped_binders_are_rejected() {
    let mut f = Fixture::new();
    // ∀(n: int). ∃(b: bool). n ⊃ token — Var(1) is the int, not the bool
    let (n, token) = (f.bound(1), f.token());
    let guarded = f.term(StaticTerm::Guard(n, token));
    let exists = f.term(StaticTerm::Exists(boolean(), guarded));
    let forall = f.term(StaticTerm::Forall(int(), exists));
    assert_eq!(
        f.check(forall),
        Err(KindError::KindMismatch {
            term: n,
            shown: "a0".into(),
            expected: boolean(),
            found: int()
        })
    );
}

#[test]
fn quantifier_body_sees_free_variables() {
    let mut f = Fixture::new();
    // ∃(n: int). p ⊃ token, with p a free bool
    let (p, token) = (f.free(boolean()), f.token());
    let guarded = f.term(StaticTerm::Guard(p, token));
    let exists = f.term(StaticTerm::Exists(int(), guarded));
    assert_eq!(f.check(exists), Ok(ty()));
}

#[test]
fn var_beyond_a_quantifier_is_unbound() {
    let mut f = Fixture::new();
    let escaped = f.bound(1);
    let forall = f.term(StaticTerm::Forall(int(), escaped));
    assert_eq!(
        f.check(forall),
        Err(KindError::UnboundVar {
            term: escaped,
            index: 1,
            depth: 1
        })
    );
}

#[test]
fn constructor_result_comes_from_its_signature() {
    let mut f = Fixture::new();
    let one = f.lit(1);
    assert_eq!(f.check(one), Ok(int()));
    let two = f.lit(2);
    let sum = f.int_con(IntStaticCon::Add, vec![one, two]);
    assert_eq!(f.check(sum), Ok(int()));
    let geq = f.int_con(IntStaticCon::Geq, vec![sum, one]);
    assert_eq!(f.check(geq), Ok(boolean()));
}

#[test]
fn constructor_with_wrong_arity_is_rejected() {
    let mut f = Fixture::new();
    let one = f.lit(1);
    let add = f.int_con(IntStaticCon::Add, vec![one]);
    assert_eq!(
        f.check(add),
        Err(KindError::ArityMismatch {
            term: add,
            shown: "+(1)".into(),
            expected: 2,
            found: 1
        })
    );
}

#[test]
fn constructor_with_wrong_argument_kind_is_rejected() {
    let mut f = Fixture::new();
    let yes = f.bool_lit(true);
    let one = f.lit(1);
    let geq = f.int_con(IntStaticCon::Geq, vec![yes, one]);
    assert_eq!(
        f.check(geq),
        Err(KindError::KindMismatch {
            term: yes,
            shown: "true".into(),
            expected: int(),
            found: boolean()
        })
    );
}

#[test]
fn bool_literals_have_kind_bool() {
    let mut f = Fixture::new();
    let no = f.bool_lit(false);
    assert_eq!(f.check(no), Ok(boolean()));
}

#[test]
fn forall_binds_var_zero_in_its_body() {
    let mut f = Fixture::new();
    // ∀(n: int). (n ≥ 0) ⊃ token
    let (n, zero) = (f.bound(0), f.lit(0));
    let guard = f.int_con(IntStaticCon::Geq, vec![n, zero]);
    let token = f.token();
    let guarded = f.term(StaticTerm::Guard(guard, token));
    let forall = f.term(StaticTerm::Forall(int(), guarded));
    assert_eq!(f.check(forall), Ok(ty()));
}

#[test]
fn quantifier_body_must_be_a_type() {
    let mut f = Fixture::new();
    // ∃(n: int). n ≥ 0 — the body is a bool, not a type
    let (n, zero) = (f.bound(0), f.lit(0));
    let geq = f.int_con(IntStaticCon::Geq, vec![n, zero]);
    let exists = f.term(StaticTerm::Exists(int(), geq));
    assert_eq!(
        f.check(exists),
        Err(KindError::KindMismatch {
            term: geq,
            shown: "≥(a0, 0)".into(),
            expected: ty(),
            found: boolean()
        })
    );
}

#[test]
fn guard_and_assert_need_a_bool_then_a_type() {
    let mut f = Fixture::new();
    let (yes, token) = (f.bool_lit(true), f.token());
    let assert = f.term(StaticTerm::Assert(yes, token));
    assert_eq!(f.check(assert), Ok(ty()));

    let swapped = f.term(StaticTerm::Guard(token, yes));
    assert_eq!(
        f.check(swapped),
        Err(KindError::KindMismatch {
            term: token,
            shown: "token".into(),
            expected: boolean(),
            found: ty()
        })
    );
}

#[test]
fn tuple_and_function_types_take_lists_of_types() {
    let mut f = Fixture::new();
    let token = f.token();
    let triple = f.types(vec![token, token, token]);
    assert_eq!(f.check(triple), Ok(types()));
    // a language's tuple type is a constructor over a list of types
    let tuple = f.term(StaticTerm::Constructor(TestCon::Tuple, vec![triple]));
    assert_eq!(f.check(tuple), Ok(ty()));
    let (args, results) = (f.types(vec![token, tuple]), f.types(vec![]));
    let fun_ty = f.fun(args, results);
    assert_eq!(f.check(fun_ty), Ok(ty()));
}

#[test]
fn function_type_results_must_be_a_list() {
    let mut f = Fixture::new();
    let token = f.token();
    let args = f.types(vec![token, token]);
    // Fn([token, token], token): the results are one type, not a list
    let fun_ty = f.fun(args, token);
    assert_eq!(
        f.check(fun_ty),
        Err(KindError::KindMismatch {
            term: token,
            shown: "token".into(),
            expected: types(),
            found: ty()
        })
    );
}

#[test]
fn terms_render_with_variables_named_by_level() {
    let mut f = Fixture::new();
    // ∀a0: int. ∃a1: bool. a1 ⊃ Fn([≥(a0, 0) ∧ token, Fn([token], [])], [])
    let (b, n, zero, token) = (f.bound(0), f.bound(1), f.lit(0), f.token());
    let nonneg = f.int_con(IntStaticCon::Geq, vec![n, zero]);
    let asserted = f.term(StaticTerm::Assert(nonneg, token));
    let (args, nothing) = (f.types(vec![token]), f.types(vec![]));
    let thunk = f.fun(args, nothing);
    let pair = f.types(vec![asserted, thunk]);
    let fun_ty = f.fun(pair, nothing);
    let guarded = f.term(StaticTerm::Guard(b, fun_ty));
    let exists = f.term(StaticTerm::Exists(boolean(), guarded));
    let forall = f.term(StaticTerm::Forall(int(), exists));
    assert_eq!(
        f.statics.display(forall, 0).to_string(),
        "∀a0: int. (∃a1: bool. (a1 ⊃ Fn([(≥(a0, 0) ∧ token), Fn([token], [])], [])))"
    );
    assert_eq!(f.check(forall), Ok(ty()));
    let list_var = f.term(StaticTerm::Forall(types(), token));
    assert_eq!(
        f.statics.display(list_var, 0).to_string(),
        "∀a0: [type]. token"
    );
    // the same body under a context of one variable, and an unbound variable
    assert_eq!(f.statics.display(nonneg, 2).to_string(), "≥(a0, 0)");
    let dangling = f.bound(3);
    assert_eq!(f.statics.display(dangling, 1).to_string(), "?3");
    let free = f.free(int());
    assert_eq!(f.statics.display(free, 0).to_string(), "x0");
}

#[test]
fn free_variables_render_by_their_name_hint() {
    let mut f = Fixture::new();
    let named = f.statics.fresh_var(int(), Some("n".into()));
    let n = f.term(StaticTerm::Free(named));
    let unnamed = f.free(int());
    let geq = f.int_con(IntStaticCon::Geq, vec![n, unnamed]);
    // a variable without a hint falls back to its id
    assert_eq!(f.statics.display(geq, 0).to_string(), "≥(n, x1)");
}

#[test]
fn clashing_name_hints_render_with_their_id() {
    let mut f = Fixture::new();
    let mut named = |name: &str| {
        let var = f.statics.fresh_var(int(), Some(name.into()));
        f.term(StaticTerm::Free(var))
    };
    let (a0, n, other_n) = (named("a0"), named("n"), named("n"));
    let (bound, token) = (f.bound(0), f.token());
    let geq = f.int_con(IntStaticCon::Geq, vec![a0, bound]);
    let guarded = f.term(StaticTerm::Guard(geq, token));
    let forall = f.term(StaticTerm::Forall(int(), guarded));
    assert_eq!(
        f.statics.display(forall, 0).to_string(),
        "∀a0: int. (≥(a0#0, a0) ⊃ token)"
    );
    let sum = f.int_con(IntStaticCon::Add, vec![n, other_n]);
    assert_eq!(f.statics.display(sum, 0).to_string(), "+(n#1, n#2)");
    // on its own, `n` is unambiguous
    assert_eq!(f.statics.display(n, 0).to_string(), "n");
}

#[test]
fn errors_display_the_offending_term() {
    let mut f = Fixture::new();
    let (token, yes) = (f.token(), f.bool_lit(true));
    let swapped = f.term(StaticTerm::Guard(token, yes));
    assert_eq!(
        f.check(swapped).unwrap_err().to_string(),
        "`token` has kind `type`, but `bool` was expected"
    );
    let one = f.lit(1);
    let add = f.int_con(IntStaticCon::Add, vec![one]);
    assert_eq!(
        f.check(add).unwrap_err().to_string(),
        "`+(1)` expects 2 arguments, but got 1"
    );
}

#[test]
fn lists_have_any_length_and_their_stored_element_kind() {
    let mut f = Fixture::new();
    let token = f.token();
    let single = f.types(vec![token]);
    assert_eq!(f.check(single), Ok(types()));
    let no_types = f.types(vec![]);
    assert_eq!(f.check(no_types), Ok(types()));
    assert_eq!(f.statics.display(no_types, 0).to_string(), "[]");
    // the empty list of ints is not the empty list of types
    let no_ints = f.term(StaticTerm::Seq(BaseKind::Index(IntKind), vec![]));
    assert_eq!(f.check(no_ints), Ok(Kind::Seq(BaseKind::Index(IntKind))));
    assert!(!f.statics.term_eq(no_types, no_ints));
}

#[test]
fn list_items_must_have_the_element_kind() {
    let mut f = Fixture::new();
    let (token, one) = (f.token(), f.lit(1));
    let mixed = f.types(vec![token, one]);
    assert_eq!(
        f.check(mixed),
        Err(KindError::KindMismatch {
            term: one,
            shown: "1".into(),
            expected: ty(),
            found: int()
        })
    );
}

#[test]
fn list_items_are_single_elements() {
    let mut f = Fixture::new();
    // ∀τ̄: [type]. Fn(τ̄, []) is fine: τ̄ stands alone where a list is expected
    let (tau, token, nothing) = (f.bound(0), f.token(), f.types(vec![]));
    let alone = f.fun(tau, nothing);
    let forall = f.term(StaticTerm::Forall(types(), alone));
    assert_eq!(f.check(forall), Ok(ty()));

    // but not as an item of another list
    let mixed = f.types(vec![token, tau]);
    let fun_ty = f.fun(mixed, nothing);
    let forall = f.term(StaticTerm::Forall(types(), fun_ty));
    assert_eq!(
        f.check(forall),
        Err(KindError::KindMismatch {
            term: tau,
            shown: "a0".into(),
            expected: ty(),
            found: types()
        })
    );

    // nor is a list literal
    let inner = f.types(vec![token]);
    let nested = f.types(vec![token, inner]);
    assert_eq!(
        f.check(nested),
        Err(KindError::KindMismatch {
            term: inner,
            shown: "[token]".into(),
            expected: ty(),
            found: types()
        })
    );
}

#[test]
fn binders_and_propositions_wrap_types_not_lists() {
    let mut f = Fixture::new();
    let (token, yes) = (f.token(), f.bool_lit(true));
    let list = f.types(vec![token]);
    let exists = f.term(StaticTerm::Exists(int(), list));
    let asserted = f.term(StaticTerm::Assert(yes, list));
    for term in [exists, asserted] {
        assert_eq!(
            f.check(term),
            Err(KindError::KindMismatch {
                term: list,
                shown: "[token]".into(),
                expected: ty(),
                found: types()
            })
        );
    }
}

#[test]
fn constructors_take_lists_of_index_kinds() {
    let mut f = Fixture::new();
    // Tensor(token, n̄) under ∀n̄: [int], and Tensor(token, [2, 3])
    let (dims, token, two, three) = (f.bound(0), f.token(), f.lit(2), f.lit(3));
    let tensor = f.term(StaticTerm::Constructor(TestCon::Tensor, vec![token, dims]));
    let forall = f.term(StaticTerm::Forall(
        Kind::Seq(BaseKind::Index(IntKind)),
        tensor,
    ));
    assert_eq!(f.check(forall), Ok(ty()));
    assert_eq!(
        f.statics.display(forall, 0).to_string(),
        "∀a0: [int]. Tensor(token, a0)"
    );
    let shape = f.term(StaticTerm::Seq(BaseKind::Index(IntKind), vec![two, three]));
    let fixed = f.term(StaticTerm::Constructor(TestCon::Tensor, vec![token, shape]));
    assert_eq!(f.check(fixed), Ok(ty()));

    // a single int where the list is expected
    let bad = f.term(StaticTerm::Constructor(TestCon::Tensor, vec![token, two]));
    assert_eq!(
        f.check(bad),
        Err(KindError::KindMismatch {
            term: two,
            shown: "2".into(),
            expected: Kind::Seq(BaseKind::Index(IntKind)),
            found: int()
        })
    );
}

#[test]
fn term_eq_compares_structure_not_ids() {
    let mut f = Fixture::new();
    // two separately allocated copies of ∀(n: int). (n ≥ 0) ⊃ Tuple([token, token])
    let build = |f: &mut Fixture| {
        let (n, zero, token) = (f.bound(0), f.lit(0), f.token());
        let guard = f.int_con(IntStaticCon::Geq, vec![n, zero]);
        let pair = f.tuple(vec![token, token]);
        let guarded = f.term(StaticTerm::Guard(guard, pair));
        f.term(StaticTerm::Forall(int(), guarded))
    };
    let (a, b) = (build(&mut f), build(&mut f));
    assert_ne!(a, b);
    assert!(f.statics.term_eq(a, b));
}

#[test]
fn term_eq_distinguishes_different_terms() {
    let mut f = Fixture::new();
    let (token, zero, one) = (f.token(), f.lit(0), f.lit(1));
    let (x, y) = (f.bound(0), f.bound(1));
    let pair = f.types(vec![token, token]);
    let triple = f.types(vec![token, token, token]);
    let forall_int = f.term(StaticTerm::Forall(int(), token));
    let forall_bool = f.term(StaticTerm::Forall(boolean(), token));
    let exists_int = f.term(StaticTerm::Exists(int(), token));
    assert!(!f.statics.term_eq(zero, one)); // different constructors
    assert!(!f.statics.term_eq(x, y)); // different bound variables
    let (n, m) = (f.free(int()), f.free(int()));
    assert!(!f.statics.term_eq(n, m)); // different free variables
    assert!(!f.statics.term_eq(pair, triple)); // different arity
    assert!(!f.statics.term_eq(forall_int, forall_bool)); // different binder kind
    assert!(!f.statics.term_eq(forall_int, exists_int)); // different quantifier
    assert!(!f.statics.term_eq(token, pair)); // different shape
}

#[test]
fn mentions_finds_free_variables_under_binders() {
    let mut f = Fixture::new();
    let var = f.statics.fresh_var(boolean(), None);
    let (p, other, token) = (f.term(StaticTerm::Free(var)), f.free(boolean()), f.token());
    let guarded = f.term(StaticTerm::Guard(p, token));
    let forall = f.term(StaticTerm::Forall(int(), guarded));
    assert!(f.statics.mentions(forall, var));
    let unrelated = f.term(StaticTerm::Guard(other, token));
    assert!(!f.statics.mentions(unrelated, var));
}

#[test]
fn unit_is_a_constructor_equal_to_any_other_unit() {
    let mut f = Fixture::new();
    let (unit, other) = (f.unit(), f.unit());
    assert_eq!(f.check(unit), Ok(ty()));
    assert_eq!(f.statics.display(unit, 0).to_string(), "unit");
    // two separately allocated units are the same type
    assert_ne!(unit, other);
    assert!(f.statics.term_eq(unit, other));
    let token = f.token();
    assert!(!f.statics.term_eq(unit, token));
}

#[test]
fn shared_terms_are_checked_under_each_relevant_binder_kind() {
    let mut f = Fixture::new();
    let (prop, token) = (f.bound(0), f.token());
    let body = f.term(StaticTerm::Guard(prop, token));
    let valid = f.term(StaticTerm::Forall(boolean(), body));
    let invalid = f.term(StaticTerm::Forall(int(), body));
    let pair = f.tuple(vec![valid, invalid]);

    assert_eq!(
        f.check(pair),
        Err(KindError::KindMismatch {
            term: prop,
            shown: "a0".into(),
            expected: boolean(),
            found: int(),
        })
    );
}

#[test]
fn shared_dags_are_traversed_without_expanding_every_path() {
    let mut f = Fixture::new();
    let build = |f: &mut Fixture| {
        let mut term = f.token();
        for _ in 0..32 {
            let left = f.term(StaticTerm::Forall(boolean(), term));
            let right = f.term(StaticTerm::Forall(int(), term));
            term = f.tuple(vec![left, right]);
        }
        term
    };

    let (a, b) = (build(&mut f), build(&mut f));
    let unused = f.statics.fresh_var(boolean(), None);
    assert_eq!(f.check(a), Ok(ty()));
    assert!(f.statics.term_eq(a, b));
    assert!(!f.statics.mentions(a, unused));

    let token = f.token();
    let invalid = f.term(StaticTerm::Guard(a, token));
    let Err(KindError::KindMismatch { shown, .. }) = f.check(invalid) else {
        panic!("expected a kind mismatch for the guard");
    };
    assert!(shown.contains('…'));
    assert!(shown.len() < 4096);
}

#[test]
fn binders_a_term_does_not_use_do_not_cause_rechecks() {
    let mut f = Fixture::new();
    // only the outermost binder is used, below 32 levels of sharing
    let outermost = f.bound(32);
    let mut term = f.int_con(IntStaticCon::IntOf, vec![outermost]);
    for _ in 0..32 {
        let left = f.term(StaticTerm::Forall(boolean(), term));
        let right = f.term(StaticTerm::Forall(int(), term));
        term = f.tuple(vec![left, right]);
    }
    let valid = f.term(StaticTerm::Forall(int(), term));
    assert_eq!(f.check(valid), Ok(ty()));
    let invalid = f.term(StaticTerm::Forall(boolean(), term));
    assert!(matches!(
        f.check(invalid),
        Err(KindError::KindMismatch { term, .. }) if term == outermost
    ));

    // the same below 100,000 nested binders
    let outermost = f.bound(99_999);
    let mut nested = f.int_con(IntStaticCon::IntOf, vec![outermost]);
    for _ in 0..100_000 {
        nested = f.term(StaticTerm::Forall(int(), nested));
    }
    assert_eq!(f.check(nested), Ok(ty()));
}

#[test]
fn deep_terms_do_not_overflow_the_stack() {
    let mut f = Fixture::new();
    let one = f.lit(1);
    let mut index = one;
    for _ in 0..100_000 {
        index = f.int_con(IntStaticCon::Add, vec![index, one]);
    }
    let mut term = f.int_con(IntStaticCon::IntOf, vec![index]);
    for _ in 0..100_000 {
        term = f.term(StaticTerm::Forall(int(), term));
    }
    assert_eq!(f.check(term), Ok(ty()));
}

#[test]
fn an_error_inside_a_term_is_reported_before_the_terms_own_mismatch() {
    let mut f = Fixture::new();
    let (one, truth, token) = (f.lit(1), f.bool_lit(true), f.token());
    let sum = f.int_con(IntStaticCon::Add, vec![one, truth]);
    // `sum` isn't a proposition either, but `true` inside it comes first
    let guard = f.term(StaticTerm::Guard(sum, token));
    assert_eq!(
        f.check(guard),
        Err(KindError::KindMismatch {
            term: truth,
            shown: "true".into(),
            expected: int(),
            found: boolean(),
        })
    );
}

#[test]
#[should_panic(expected = "not in this arena")]
fn allocation_rejects_a_child_that_does_not_exist_yet() {
    let first = Fixture::new().token();
    Fixture::new().types(vec![first, first]);
}
