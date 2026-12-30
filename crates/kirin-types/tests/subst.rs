mod common;

use common::{Fixture, int, ty};
use kirin_ir::Id;
use kirin_types::{BoolStaticCon, IntStaticCon, StaticTerm};

#[test]
fn instantiate_takes_arguments_outermost_first() {
    let mut f = Fixture::new();
    // ≥(Bound(1), Bound(0)) under the quantifiers (a, b), instantiated with (5, 3)
    let (a, b, five, three) = (f.bound(1), f.bound(0), f.lit(5), f.lit(3));
    let geq = f.int_con(IntStaticCon::Geq, vec![a, b]);
    let instantiated = f.statics.instantiate(geq, &[five, three]);
    assert_eq!(f.statics.display(instantiated, 0).to_string(), "≥(5, 3)");
}

#[test]
fn instantiate_skips_inner_binders_and_lowers_outer_indices() {
    let mut f = Fixture::new();
    // ∀(m: int). (m = Bound(1)) ⊃ token, with Bound(1) the eliminated
    // binder, and Bound(2) beyond it, which drops to Bound(1)
    let (m, a, beyond, n) = (f.bound(0), f.bound(1), f.bound(2), f.free(int()));
    let eq = f.bool_con(BoolStaticCon::Equal(int()), vec![m, a]);
    let token = f.token();
    let guarded = f.term(StaticTerm::Guard(eq, token));
    let forall = f.term(StaticTerm::Forall(int(), guarded));
    let instantiated = f.statics.instantiate(forall, &[n]);
    assert_eq!(
        f.statics.display(instantiated, 0).to_string(),
        "∀a0: int. (=(a0, x0) ⊃ token)"
    );

    let lowered = f.statics.instantiate(beyond, &[n]);
    let expected = f.bound(1);
    assert!(f.statics.term_eq(lowered, expected));
}

#[test]
fn instantiate_shares_terms_without_variables() {
    let mut f = Fixture::new();
    let (token, one) = (f.token(), f.lit(1));
    let pair = f.term(StaticTerm::Product(vec![token, token]));
    assert_eq!(f.statics.instantiate(pair, &[one]), pair);
    // without arguments, nothing changes even if the term is open
    let open = f.bound(0);
    assert_eq!(f.statics.instantiate(open, &[]), open);
}

#[test]
#[should_panic(expected = "locally closed arguments")]
fn instantiate_rejects_an_open_argument() {
    let mut f = Fixture::new();
    // under the inner binder, the argument would refer to that binder
    let (outer, open) = (f.bound(1), f.bound(0));
    let int_of = f.int_con(IntStaticCon::IntOf, vec![outer]);
    let forall = f.term(StaticTerm::Forall(int(), int_of));
    f.statics.instantiate(forall, &[open]);
}

#[test]
fn close_then_instantiate_gives_back_the_term() {
    let mut f = Fixture::new();
    let n_var = f.statics.fresh_var(int(), None);
    let p_var = f.statics.fresh_var(int(), None);
    let (n, p) = (
        f.term(StaticTerm::Free(n_var)),
        f.term(StaticTerm::Free(p_var)),
    );
    let (m, outer) = (f.bound(0), f.bound(1));
    let sum = f.int_con(IntStaticCon::Add, vec![m, outer]);
    let diff = f.int_con(IntStaticCon::Sub, vec![n, p]);
    let geq = f.int_con(IntStaticCon::Geq, vec![sum, diff]);
    let token = f.token();
    let guarded = f.term(StaticTerm::Guard(geq, token));
    let forall = f.term(StaticTerm::Forall(int(), guarded));

    let closed = f.statics.close(forall, &[n_var, p_var]);
    assert!(!f.statics.mentions(closed, n_var));
    assert!(!f.statics.mentions(closed, p_var));
    let bind_p = f.term(StaticTerm::Exists(int(), closed));
    let bind_n = f.term(StaticTerm::Exists(int(), bind_p));
    let rebound = f.term(StaticTerm::Forall(int(), bind_n));
    assert_eq!(
        f.statics.display(rebound, 0).to_string(),
        "∀a0: int. (∃a1: int. (∃a2: int. (∀a3: int. (≥(+(a3, a0), -(a1, a2)) ⊃ token))))"
    );
    assert_eq!(f.check(rebound), Ok(ty()));

    let reopened = f.statics.instantiate(closed, &[n, p]);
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
    const LEVELS: usize = 20;
    let mut f = Fixture::new();
    let mut original = f.bound(0);
    for _ in 0..LEVELS {
        original = f.term(StaticTerm::Product(vec![original, original]));
    }

    let replacement = f.token();
    let mut mapped = f.statics.instantiate(original, &[replacement]);
    let after = f.token();
    assert_eq!(
        Id::from(after).raw() - Id::from(replacement).raw() - 1,
        LEVELS
    );

    for _ in 0..LEVELS {
        let StaticTerm::Product(children) = f.statics.term(mapped) else {
            panic!("expected a shared product");
        };
        assert_eq!(children.len(), 2);
        assert_eq!(children[0], children[1]);
        mapped = children[0];
    }
    assert_eq!(mapped, replacement);
}

#[test]
fn instantiate_maps_a_shared_node_at_each_binder_depth() {
    let mut f = Fixture::new();
    let (bound, token) = (f.bound(0), f.token());
    let quantified = f.term(StaticTerm::Forall(ty(), bound));
    let pair = f.term(StaticTerm::Product(vec![bound, quantified]));
    let mapped = f.statics.instantiate(pair, &[token]);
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
