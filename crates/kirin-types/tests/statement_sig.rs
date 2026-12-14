mod common;

use common::{Fixture, TestCon, TestTerm, boolean, int, types, universal};
use kirin_types::{
    BoolStaticCon, HasTypeSig, IntSort, IntSortT, IntStaticCon, SigContext, SigError, SortError,
    SortValue, StatementSig, StaticRole, StaticTerm, StaticTermId, Statics, TypeSig,
};

type TestStatics = Statics<IntSort, TestCon>;
type TestCx<'a> = SigContext<'a, IntSort, TestCon>;

/// The signature of `op`, outside any program.
fn sig_of(
    op: &impl HasTypeSig<IntSort, TestCon>,
    statics: &mut TestStatics,
) -> StatementSig<IntSort> {
    op.type_sig(&mut SigContext::detached(statics))
        .expect("only calls need a program")
}

fn alloc(statics: &mut TestStatics, term: TestTerm) -> StaticTermId {
    statics.alloc(term)
}

fn int_con(statics: &mut TestStatics, con: IntStaticCon, args: Vec<StaticTermId>) -> StaticTermId {
    alloc(statics, StaticTerm::Constructor(TestCon::Int(con), args))
}

fn bool_con(
    statics: &mut TestStatics,
    con: BoolStaticCon<IntSort>,
    args: Vec<StaticTermId>,
) -> StaticTermId {
    alloc(statics, StaticTerm::Constructor(TestCon::Bool(con), args))
}

fn int_lit(statics: &mut TestStatics, n: i64) -> StaticTermId {
    alloc(statics, StaticTerm::Lit(SortValue::Index(IntSortT(n))))
}

/// `if %cond then {..} else {..}`, with the fields of `kirin_scf::If`.
struct If;

impl HasTypeSig<IntSort, TestCon> for If {
    /// ```text
    /// ∀τ̄:[type]. ∀b:bool. [bool(b)] ⇒ [τ̄]
    ///   { then: b ⊃ [] ⇒ [τ̄],  else: ¬b ⊃ [] ⇒ [τ̄] }
    /// ```
    fn type_sig(&self, cx: &mut TestCx<'_>) -> Result<StatementSig<IntSort>, SigError> {
        let statics = cx.statics();
        let (tau, b) = (
            alloc(statics, StaticTerm::Bound(1)),
            alloc(statics, StaticTerm::Bound(0)),
        );
        let bool_b = bool_con(statics, BoolStaticCon::BoolOf, vec![b]);
        let not_b = bool_con(statics, BoolStaticCon::Not, vec![b]);
        // the arms have no quantifiers of their own, so `τ̄` and `b` keep
        // their indices
        Ok(StatementSig {
            sig: universal(vec![types(), boolean()], vec![], vec![bool_b], vec![tau]),
            blocks: vec![
                universal(vec![], vec![b], vec![], vec![tau]),
                universal(vec![], vec![not_b], vec![], vec![tau]),
            ],
            implicit: vec![],
        })
    }
}

/// `for %i in %s..%e step %z iter_args(..) do {..}`, with the fields of
/// `kirin_scf::For`.
struct For;

impl HasTypeSig<IntSort, TestCon> for For {
    /// ```text
    /// ∀s e z: int. ∀τ̄: [type]. [z ≥ 1] ⊃ [int(s), int(e), int(z), τ̄] ⇒ [τ̄]
    ///   { body: ∀i: int. [i ≥ s, e ≥ i + 1] ⊃ [int(i), τ̄] ⇒ [τ̄] }
    /// ```
    fn type_sig(&self, cx: &mut TestCx<'_>) -> Result<StatementSig<IntSort>, SigError> {
        let statics = cx.statics();
        let [s, e, z, tau] = [3, 2, 1, 0].map(|i| alloc(statics, StaticTerm::Bound(i)));
        let one = int_lit(statics, 1);
        let positive = int_con(statics, IntStaticCon::Geq, vec![z, one]);
        let [int_s, int_e, int_z] =
            [s, e, z].map(|n| int_con(statics, IntStaticCon::IntOf, vec![n]));
        let sig = universal(
            vec![int(), int(), int(), types()],
            vec![positive],
            vec![int_s, int_e, int_z, tau],
            vec![tau],
        );

        // under the body's `∀i` too: everything else moves out by one
        let [s, e, tau, i] = [4, 3, 1, 0].map(|i| alloc(statics, StaticTerm::Bound(i)));
        let from_start = int_con(statics, IntStaticCon::Geq, vec![i, s]);
        let next = int_con(statics, IntStaticCon::Add, vec![i, one]);
        let before_end = int_con(statics, IntStaticCon::Geq, vec![e, next]);
        let int_i = int_con(statics, IntStaticCon::IntOf, vec![i]);
        let body = TypeSig {
            quantifiers: vec![int()],
            ..universal(
                vec![],
                vec![from_start, before_end],
                vec![int_i, tau],
                vec![tau],
            )
        };
        Ok(StatementSig {
            sig,
            blocks: vec![body],
            implicit: vec![],
        })
    }
}

/// `constant <value>`: a signature that depends on an attribute.
struct Constant {
    value: i64,
}

impl HasTypeSig<IntSort, TestCon> for Constant {
    /// `[] ⇒ [int(value)]`
    fn type_sig(&self, cx: &mut TestCx<'_>) -> Result<StatementSig<IntSort>, SigError> {
        let statics = cx.statics();
        let value = int_lit(statics, self.value);
        let int_value = int_con(statics, IntStaticCon::IntOf, vec![value]);
        Ok(StatementSig {
            sig: universal(vec![], vec![], vec![], vec![int_value]),
            blocks: vec![],
            implicit: vec![],
        })
    }
}

#[test]
fn if_arms_assume_the_condition() {
    let mut f = Fixture::new();
    let sig = sig_of(&If, &mut f.statics);
    assert_eq!(f.statics.check_statement_sig(&sig), Ok(()));

    // a use with `b = true`: the else arm may assume `¬true`, i.e. it is dead
    let (token, yes) = (f.token(), f.bool_lit(true));
    let list = f.types(vec![token]);
    let guard = f.statics.instantiate(sig.blocks[1].guards[0], &[list, yes]);
    let reduced = f.statics.reduce(guard).unwrap();
    assert_eq!(
        *f.statics.terms[reduced],
        StaticTerm::Lit(SortValue::Bool(false))
    );
    let yielded = f
        .statics
        .instantiate(sig.blocks[1].results[0], &[list, yes]);
    assert!(f.statics.term_eq(yielded, list));
}

#[test]
fn for_body_quantifies_the_induction_variable() {
    let mut f = Fixture::new();
    let sig = sig_of(&For, &mut f.statics);
    assert_eq!(f.statics.check_statement_sig(&sig), Ok(()));

    // open the body: the statement's static arguments, then a rigid `i`
    let (start, end, step, token) = (f.lit(0), f.lit(10), f.lit(1), f.token());
    let list = f.types(vec![token]);
    let i = f.statics.fresh_var(int(), Some("i".into()));
    let i = f.term(StaticTerm::Free(i));
    let opened = [start, end, step, list, i];
    let body = &sig.blocks[0];
    let iv = f.statics.instantiate(body.args[0], &opened);
    assert_eq!(f.statics.display(iv, 0).to_string(), "int(i)");
    let before_end = f.statics.instantiate(body.guards[1], &opened);
    assert_eq!(
        f.statics.display(before_end, 0).to_string(),
        "≥(Index(IntSortT(10)), +(i, Index(IntSortT(1))))"
    );
    let carried = f.statics.instantiate(body.args[1], &opened);
    assert!(f.statics.term_eq(carried, list));
}

#[test]
fn blocks_do_not_see_the_existentials() {
    let mut f = Fixture::new();
    let b = f.bound(0);
    let sig = StatementSig {
        sig: TypeSig {
            existentials: vec![boolean()],
            ..universal(vec![], vec![], vec![], vec![])
        },
        blocks: vec![universal(vec![], vec![b], vec![], vec![])],
        implicit: vec![],
    };
    assert_eq!(
        f.statics.check_statement_sig(&sig),
        Err(SortError::UnboundVar {
            term: b,
            index: 0,
            depth: 0
        })
    );
}

#[test]
fn block_entries_are_checked_like_statement_entries() {
    let mut f = Fixture::new();
    let (one, token, yes) = (f.lit(1), f.token(), f.bool_lit(true));
    let statement = |blocks| StatementSig {
        sig: universal(vec![], vec![], vec![], vec![]),
        blocks,
        implicit: vec![],
    };

    let sig = statement(vec![universal(vec![], vec![], vec![], vec![one])]);
    assert!(matches!(
        f.statics.check_statement_sig(&sig),
        Err(SortError::SortMismatch { term, .. }) if term == one
    ));

    let guarded = f.term(StaticTerm::Guard(yes, token));
    let sig = statement(vec![universal(vec![], vec![], vec![guarded], vec![])]);
    assert!(matches!(
        f.statics.check_statement_sig(&sig),
        Err(SortError::NotPrenex { term, .. }) if term == guarded
    ));
}

#[test]
fn a_signature_may_depend_on_attributes() {
    let mut f = Fixture::new();
    let [five, also_five, six] = [5, 5, 6].map(|value| sig_of(&Constant { value }, &mut f.statics));
    for sig in [&five, &also_five, &six] {
        assert_eq!(f.statics.check_statement_sig(sig), Ok(()));
    }
    assert_eq!(
        f.statics.display(five.sig.results[0], 0).to_string(),
        "int(Index(IntSortT(5)))"
    );
    assert!(
        f.statics
            .term_eq(five.sig.results[0], also_five.sig.results[0])
    );
    assert!(!f.statics.term_eq(five.sig.results[0], six.sig.results[0]));
}

#[test]
fn statements_run_unless_they_say_otherwise() {
    assert_eq!(If.role(), StaticRole::Runtime);
    assert_eq!(Constant { value: 1 }.role(), StaticRole::Runtime);
}

#[test]
fn a_quantifier_no_entry_mentions_is_rejected() {
    // `∀n m: int. [int(n)] ⇒ [int(n)]`: nothing at a use could determine `m`
    let mut f = Fixture::new();
    let n = f.bound(1);
    let int_n = f.int_con(IntStaticCon::IntOf, vec![n]);
    let sig = StatementSig {
        sig: universal(vec![int(), int()], vec![], vec![int_n], vec![int_n]),
        blocks: vec![],
        implicit: vec![],
    };
    assert_eq!(
        f.statics.check_statement_sig(&sig),
        Err(SortError::UnusedQuantifier {
            index: 1,
            shown: "∀a0: int, a1: int. [int(a0)] ⇒ [int(a0)]".into()
        })
    );
}

#[test]
fn a_quantifier_only_a_guard_mentions_is_rejected() {
    // `∀n: int. n ≥ 1 ⊃ [] ⇒ []`: the guard constrains `n`, but determines
    // it at no use
    let mut f = Fixture::new();
    let (n, one) = (f.bound(0), f.lit(1));
    let positive = f.int_con(IntStaticCon::Geq, vec![n, one]);
    let sig = StatementSig {
        sig: universal(vec![int()], vec![positive], vec![], vec![]),
        blocks: vec![],
        implicit: vec![],
    };
    assert!(matches!(
        f.statics.check_statement_sig(&sig),
        Err(SortError::UnusedQuantifier { index: 0, .. })
    ));
}

#[test]
fn a_quantifier_a_result_mentions_under_an_existential_is_used() {
    // `∀n: int. [] ⇒ ∃k: int. [int(n)]`: under `∃k`, `n` is `Bound(1)`
    let mut f = Fixture::new();
    let n = f.bound(1);
    let int_n = f.int_con(IntStaticCon::IntOf, vec![n]);
    let sig = StatementSig {
        sig: TypeSig {
            existentials: vec![int()],
            ..universal(vec![int()], vec![], vec![], vec![int_n])
        },
        blocks: vec![],
        implicit: vec![],
    };
    assert_eq!(f.statics.check_statement_sig(&sig), Ok(()));
}
