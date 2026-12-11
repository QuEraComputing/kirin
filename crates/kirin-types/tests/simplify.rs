//! Simplifying the typings of single-block functions of the test dialect:
//! elimination, classification and discharge.

mod common;

use common::infer::{InferStatics, Known, elaborate, ty_con};
use common::{int, universal};
use kirin_test_languages::{InferCon, InferTypeCon};
use kirin_types::{
    BaseSort, BaseTheory, BoolStaticCon, FunctionSig, InferError, IntSort, IntSortT, IntStaticCon,
    Sequent, SortError, SortValue, StaticTerm, StaticTermId, StaticVarId, Statics, Theory, Verdict,
};

/// Elaborates and simplifies the function `name` of `source`, rendering the
/// result.
fn simplify(
    source: &str,
    name: &str,
    known: Known,
    runtime: bool,
    theory: &dyn Theory<IntSort, InferCon>,
) -> Result<String, InferError<IntSort>> {
    let mut statics = InferStatics::default();
    simplify_in(&mut statics, source, name, known, runtime, theory)
}

/// [`simplify`], with the signatures in `known` built in `statics`.
fn simplify_in(
    statics: &mut InferStatics,
    source: &str,
    name: &str,
    known: Known,
    runtime: bool,
    theory: &dyn Theory<IntSort, InferCon>,
) -> Result<String, InferError<IntSort>> {
    let typing = elaborate(source, name, statics, known, runtime).expect("elaborates");
    let simplified = typing.simplify(statics, theory)?;
    Ok(simplified.display(statics).to_string())
}

/// Simplifies `@f` of `source` with [`BaseTheory`], expecting success.
fn render(source: &str) -> String {
    simplify(source, "f", vec![], false, &BaseTheory).expect("simplifies")
}

/// [`render`] for `@f` as the entry function.
fn render_entry(source: &str) -> String {
    simplify(source, "f", vec![], true, &BaseTheory).expect("simplifies")
}

/// The `shown` of an error that has one, with its variant's name.
fn error(err: InferError<IntSort>) -> (&'static str, String) {
    match err {
        InferError::Unsat { shown, .. } => ("unsat", shown),
        InferError::Undetermined { shown, .. } => ("undetermined", shown),
        InferError::EntryOpen { shown, .. } => ("entry open", shown),
        err => panic!("unexpected error {err:?}"),
    }
}

/// [`BaseTheory`], whose `solve_for_var` also solves `add(n, v) = r` for `v`
/// as `v := sub(r, n)`.
struct SubtractTheory;

impl Theory<IntSort, InferCon> for SubtractTheory {
    fn decide(
        &self,
        statics: &mut InferStatics,
        sequent: &Sequent<'_>,
    ) -> Result<Verdict, SortError<IntSort>> {
        BaseTheory.decide(statics, sequent)
    }

    fn solve_for_var(
        &self,
        statics: &mut InferStatics,
        var: StaticVarId,
        lhs: StaticTermId,
        rhs: StaticTermId,
    ) -> Option<StaticTermId> {
        for (sum, total) in [(lhs, rhs), (rhs, lhs)] {
            let StaticTerm::Constructor(InferCon::Int(IntStaticCon::Add), args) =
                &*statics.terms[sum]
            else {
                continue;
            };
            let &[n, v] = args.as_slice() else {
                continue;
            };
            if *statics.terms[v] == StaticTerm::Free(var) && !statics.mentions(n, var) {
                return Some(statics.alloc(StaticTerm::Constructor(
                    InferCon::Int(IntStaticCon::Sub),
                    vec![total, n],
                )));
            }
        }
        None
    }
}

/// `g : ∀n m:int. guard ⊃ [int(n), int(m)] ⇒ [int(n)]`, with `guard`
/// built from `n` and `m`.
fn guarded_g(
    statics: &mut InferStatics,
    guard: impl Fn(&mut InferStatics, StaticTermId, StaticTermId) -> StaticTermId,
) -> FunctionSig<IntSort> {
    let (n, m) = (
        statics.alloc(StaticTerm::Bound(1)),
        statics.alloc(StaticTerm::Bound(0)),
    );
    let guard = guard(statics, n, m);
    let int_n = ty_con(statics, InferTypeCon::Int, vec![n]);
    let int_m = ty_con(statics, InferTypeCon::Int, vec![m]);
    FunctionSig {
        sig: universal(
            vec![int(), int()],
            vec![guard],
            vec![int_n, int_m],
            vec![int_n],
        ),
        implicit: vec![],
    }
}

fn prop(statics: &mut InferStatics, con: InferCon, args: Vec<StaticTermId>) -> StaticTermId {
    statics.alloc(StaticTerm::Constructor(con, args))
}

fn eq(statics: &mut InferStatics, n: StaticTermId, m: StaticTermId) -> StaticTermId {
    let equal = BoolStaticCon::Equal(BaseSort::Index(IntSort)).into();
    prop(statics, equal, vec![n, m])
}

fn and(statics: &mut InferStatics, p: StaticTermId, q: StaticTermId) -> StaticTermId {
    prop(statics, BoolStaticCon::And.into(), vec![p, q])
}

fn ge_one(statics: &mut InferStatics, n: StaticTermId) -> StaticTermId {
    let one = statics.alloc(StaticTerm::Lit(SortValue::Index(IntSortT(1))));
    prop(statics, InferCon::Int(IntStaticCon::Geq), vec![n, one])
}

/// `@f`, which calls `@g` with its parameter and a local unknown.
const CALLS_G: &str = "
stage @source fn @g(int(n), int(m)) -> int(n);
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %u = unknown -> _;
    %r = call @g(%x, %u) -> _;
    ret %u;
  }
}
";

#[test]
fn a_straight_line_function_binds_every_quantifier() {
    let source = "
stage @source fn @f(int(a), int(b)) -> _;
specialize @source fn @f(int(a), int(b)) -> _ {
  ^entry(%x: int(a), %y: int(b)) {
    %c = constant 1 -> _;
    %s = add %x, %c -> _;
    %t = add %s, %y -> _;
    ret %t;
  }
}
";
    let mut statics = Statics::default();
    let typing = elaborate(source, "f", &mut statics, vec![], false).expect("elaborates");
    let simplified = typing
        .simplify(&mut statics, &BaseTheory)
        .expect("simplifies");
    assert_eq!(
        simplified.display(&statics).to_string(),
        "\
bindings:
  %s.0 := a
  %s.1 := Index(IntSortT(1))
  %t.0 := add(a, Index(IntSortT(1)))
  %t.1 := b
open: []
guards:
checks:"
    );
    // the bindings are idempotent: one pass resolves the return type
    let ret = simplified.apply(&mut statics, typing.returns[0]);
    assert_eq!(
        statics.display(ret, 0).to_string(),
        "int(add(add(a, Index(IntSortT(1))), b))"
    );
}

#[test]
fn an_equation_between_interface_indices_becomes_a_guard() {
    let source = "
stage @source fn @f(int(a), int(b)) -> _;
specialize @source fn @f(int(a), int(b)) -> _ {
  ^entry(%x: int(a), %y: int(b)) {
    same %x, %y;
    ret %x;
  }
}
";
    assert_eq!(
        render(source),
        "\
bindings:
  %0.0 := a
open: []
guards:
  eq(b, a)
checks:"
    );
}

#[test]
fn a_primitives_guard_flows_up() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %z = pred %x -> _;
    ret %z;
  }
}
";
    assert_eq!(
        render(source),
        "\
bindings:
  %z.0 := a
open: []
guards:
  ge(a, Index(IntSortT(1)))
checks:"
    );
}

#[test]
fn residue_joins_the_hypotheses() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %y = pred %x -> _;
    %z = pred %x -> _;
    ret %z;
  }
}
";
    assert_eq!(
        render(source),
        "\
bindings:
  %y.0 := a
  %z.0 := a
open: []
guards:
  ge(a, Index(IntSortT(1)))
checks:"
    );
}

#[test]
fn an_assert_discharges_a_later_guard() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %c = constant 1 -> _;
    %b = ge %x, %c -> _;
    check %b;
    %z = pred %x -> _;
    ret %z;
  }
}
";
    assert!(render(source).ends_with("guards:\nchecks:"));
}

#[test]
fn earlier_asserts_are_the_premise_of_a_guard() {
    let source = "
stage @source fn @f(int(a), int(b)) -> _;
specialize @source fn @f(int(a), int(b)) -> _ {
  ^entry(%x: int(a), %y: int(b)) {
    %c = constant 2 -> _;
    %g = ge %x, %c -> _;
    check %g;
    %z = pred %y -> _;
    ret %z;
  }
}
";
    assert!(
        render(source).ends_with(
            "guards:\n  implies(ge(a, Index(IntSortT(2))), ge(b, Index(IntSortT(1))))\nchecks:"
        ),
        "{}",
        render(source)
    );
}

#[test]
fn a_goal_that_can_never_hold_is_unsat() {
    let source = "
stage @source fn @f() -> _;
specialize @source fn @f() -> _ {
  ^entry() {
    %c = constant 0 -> _;
    %z = pred %c -> _;
    ret %z;
  }
}
";
    let err = simplify(source, "f", vec![], false, &BaseTheory).unwrap_err();
    assert_eq!(
        error(err),
        ("unsat", "ge(Index(IntSortT(0)), Index(IntSortT(1)))".into())
    );
}

const ADD_K: &str = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %c = constant 10 -> int(add(a, k));
    ret %c;
  }
}
";

#[test]
fn an_index_inside_a_term_needs_the_theory_to_determine_it() {
    let err = simplify(ADD_K, "f", vec![], false, &BaseTheory).unwrap_err();
    assert_eq!(error(err), ("undetermined", "k".into()));
}

#[test]
fn the_theory_solves_for_an_index_and_the_equation_is_not_asked_again() {
    assert_eq!(
        simplify(ADD_K, "f", vec![], false, &SubtractTheory).expect("simplifies"),
        "\
bindings:
  k := sub(Index(IntSortT(10)), a)
open: []
guards:
checks:"
    );
}

#[test]
fn a_local_unknown_stays_open() {
    let source = "
stage @source fn @f() -> _;
specialize @source fn @f() -> _ {
  ^entry() {
    %u = unknown -> _;
    ret %u;
  }
}
";
    assert_eq!(render(source), "bindings:\nopen: [%u.0]\nguards:\nchecks:");
}

#[test]
fn a_determine_index_is_bound_before_an_implicit_one() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %u = unknown -> _;
    %s = add %u, %x -> _;
    ret %s;
  }
}
";
    assert_eq!(
        render(source),
        "\
bindings:
  %s.0 := %u.0
  %s.1 := a
open: [%u.0]
guards:
checks:"
    );
}

#[test]
fn an_interface_index_determines_an_unknown() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %u = unknown -> _;
    same %u, %x;
    ret %u;
  }
}
";
    assert_eq!(
        render(source),
        "\
bindings:
  %1.0 := a
  %u.0 := a
open: []
guards:
checks:"
    );
}

#[test]
fn an_objective_flows_up_undecided() {
    let source = "
stage @source fn @f() -> _;
specialize @source fn @f() -> _ {
  ^entry() {
    %u = unknown -> _;
    minimize %u;
    ret %u;
  }
}
";
    assert_eq!(
        render(source),
        "\
bindings:
  %1.0 := %u.0
open: [%u.0]
guards:
  minimize(%u.0)
checks:"
    );
}

/// `@f`, which states `%u ⋈ %x` for a local unknown `%u`, with the
/// comparison `cmp` (`eq` or `ge`) and the statement `stmt` (`require` or
/// `check`).
fn compares_unknown(cmp: &str, stmt: &str) -> String {
    format!(
        "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {{
  ^entry(%x: int(a)) {{
    %u = unknown -> _;
    %b = {cmp} %u, %x -> _;
    {stmt} %b;
    ret %u;
  }}
}}
"
    )
}

#[test]
fn an_obligations_equation_determines() {
    assert_eq!(
        render(&compares_unknown("eq", "require")),
        "\
bindings:
  %b.0 := a
  %b.1 := a
  %2.0 := eq(a, a)
  %u.0 := a
open: []
guards:
checks:"
    );
}

#[test]
fn only_equations_determine() {
    assert!(
        render(&compares_unknown("ge", "require"))
            .ends_with("open: [%u.0]\nguards:\n  ge(%u.0, a)\nchecks:")
    );
}

#[test]
fn an_assert_does_not_determine() {
    assert!(render(&compares_unknown("eq", "check")).ends_with("open: [%u.0]\nguards:\nchecks:"));
}

#[test]
fn an_equation_in_a_conjunction_determines() {
    let mut statics = InferStatics::default();
    // g's guard: `eq(n, m) ∧ ge(m, 1)`
    let g = guarded_g(&mut statics, |statics, n, m| {
        let equal = eq(statics, n, m);
        let positive = ge_one(statics, m);
        and(statics, equal, positive)
    });
    let rendered = simplify_in(
        &mut statics,
        CALLS_G,
        "f",
        vec![("g", g)],
        false,
        &BaseTheory,
    )
    .expect("simplifies");
    assert!(
        rendered.ends_with("open: []\nguards:\n  ge(a, Index(IntSortT(1)))\nchecks:"),
        "{rendered}"
    );
}

#[test]
fn nested_conjunctions_are_flattened_and_their_objectives_routed() {
    let mut statics = InferStatics::default();
    // g's guard: `ge(n, 1) ∧ (eq(n, m) ∧ minimize(m))`
    let g = guarded_g(&mut statics, |statics, n, m| {
        let positive = ge_one(statics, n);
        let equal = eq(statics, n, m);
        let objective = prop(statics, InferCon::Minimize, vec![m]);
        let rest = and(statics, equal, objective);
        and(statics, positive, rest)
    });
    let rendered = simplify_in(
        &mut statics,
        CALLS_G,
        "f",
        vec![("g", g)],
        false,
        &BaseTheory,
    )
    .expect("simplifies");
    assert!(
        rendered
            .ends_with("open: []\nguards:\n  ge(a, Index(IntSortT(1)))\n  minimize(a)\nchecks:"),
        "{rendered}"
    );
}

#[test]
fn entry_residue_becomes_a_check() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %z = pred %x -> _;
    ret %z;
  }
}
";
    assert!(render_entry(source).ends_with("guards:\nchecks:\n  ge(a, Index(IntSortT(1)))"));
}

#[test]
fn an_open_unknown_in_the_entry_function_is_an_error() {
    let source = "
stage @source fn @f() -> _;
specialize @source fn @f() -> _ {
  ^entry() {
    %u = unknown -> _;
    ret %u;
  }
}
";
    let err = simplify(source, "f", vec![], true, &BaseTheory).unwrap_err();
    assert_eq!(error(err), ("entry open", "%u.0".into()));
}

#[test]
fn a_determined_unknown_is_allowed_in_the_entry_function() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    %u = unknown -> _;
    same %u, %x;
    ret %u;
  }
}
";
    assert!(render_entry(source).contains("  %u.0 := a\nopen: []"));
}

#[test]
fn an_objective_in_the_entry_function_is_an_error() {
    let source = "
stage @source fn @f(int(a)) -> _;
specialize @source fn @f(int(a)) -> _ {
  ^entry(%x: int(a)) {
    minimize %x;
    ret %x;
  }
}
";
    let err = simplify(source, "f", vec![], true, &BaseTheory).unwrap_err();
    assert_eq!(error(err), ("entry open", "minimize(a)".into()));
}

#[test]
fn an_obligations_equation_determines_in_the_entry_function() {
    let rendered = simplify(
        &compares_unknown("eq", "require"),
        "f",
        vec![],
        true,
        &BaseTheory,
    )
    .expect("simplifies");
    assert!(
        rendered.ends_with("  %u.0 := a\nopen: []\nguards:\nchecks:"),
        "{rendered}"
    );
}
