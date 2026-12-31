mod common;

use common::{Fixture, TestCon, boolean, int, ty};
use kirin_test_utils::types::assert_eval_matches_signature;
use kirin_types::{
    BaseKind, BoolStaticCon, IntKind, IntKindT, IntStaticCon, KindError, KindValue, StaticSig,
    UnitStaticCon,
};

#[test]
fn connectives_and_equality_have_kind_bool() {
    use BoolStaticCon::*;
    let mut f = Fixture::new();
    let (p, q, n) = (f.free(boolean()), f.free(boolean()), f.free(int()));
    let zero = f.lit(0);
    let not = f.bool_con(Not, vec![p]);
    let and = f.bool_con(And, vec![not, q]);
    let eq = f.bool_con(Equal(BaseKind::Index(IntKind)), vec![n, zero]);
    let implies = f.bool_con(Implies, vec![and, eq]);
    let or = f.bool_con(Or, vec![implies, p]);
    assert_eq!(f.check(or), Ok(boolean()));
    assert_eq!(
        f.statics.display(or, 0).to_string(),
        "∨(⇒(∧(¬(x0), x1), =(x2, 0)), x0)"
    );
}

#[test]
fn equality_compares_terms_of_its_kind() {
    let mut f = Fixture::new();
    let (p, zero) = (f.free(boolean()), f.lit(0));
    let eq = f.bool_con(
        BoolStaticCon::Equal(BaseKind::Index(IntKind)),
        vec![p, zero],
    );
    assert_eq!(
        f.check(eq),
        Err(KindError::KindMismatch {
            term: p,
            shown: "x0".into(),
            expected: int(),
            found: boolean()
        })
    );
}

#[test]
fn bool_of_is_the_singleton_type_of_a_proposition() {
    let mut f = Fixture::new();
    let (n, zero) = (f.free(int()), f.lit(0));
    let geq = f.int_con(IntStaticCon::Geq, vec![n, zero]);
    let bool_of = f.bool_con(BoolStaticCon::BoolOf, vec![geq]);
    assert_eq!(f.check(bool_of), Ok(ty()));
    assert_eq!(f.statics.display(bool_of, 0).to_string(), "bool(≥(x0, 0))");
}

#[test]
fn equality_is_distinguished_by_its_kind() {
    let mut f = Fixture::new();
    let n = f.free(int());
    let eq_int = f.bool_con(BoolStaticCon::Equal(BaseKind::Index(IntKind)), vec![n, n]);
    let eq_bool = f.bool_con(BoolStaticCon::Equal(BaseKind::Bool), vec![n, n]);
    assert!(!f.statics.term_eq(eq_int, eq_bool));
}

#[test]
fn int_of_is_the_singleton_type_of_an_integer() {
    let mut f = Fixture::new();
    let n = f.free(int());
    let int_of = f.int_con(IntStaticCon::IntOf, vec![n]);
    assert_eq!(f.check(int_of), Ok(ty()));
    assert_eq!(f.statics.display(int_of, 0).to_string(), "int(x0)");

    // its argument is an integer, not a type
    let token = f.token();
    let wrong = f.int_con(IntStaticCon::IntOf, vec![token]);
    assert_eq!(
        f.check(wrong),
        Err(KindError::KindMismatch {
            term: token,
            shown: "token".into(),
            expected: int(),
            found: ty()
        })
    );
}

#[test]
fn constructors_evaluate_across_kinds() {
    let (two, three) = (KindValue::Index(IntKindT(2)), KindValue::Index(IntKindT(3)));
    let int_eval = |con: IntStaticCon<IntKind>, args: &[KindValue<IntKindT>]| con.eval(args);
    let bool_eval = |con: BoolStaticCon<IntKind>, args: &[KindValue<IntKindT>]| con.eval(args);

    // int ⇒ int, and int ⇒ bool
    assert_eq!(
        int_eval(IntStaticCon::Add, &[two, three]),
        Some(KindValue::Index(IntKindT(5)))
    );
    assert_eq!(
        int_eval(IntStaticCon::Geq, &[two, three]),
        Some(KindValue::Bool(false))
    );
    // equality at `int` compares integers
    assert_eq!(
        bool_eval(
            BoolStaticCon::Equal(BaseKind::Index(IntKind)),
            &[three, three]
        ),
        Some(KindValue::Bool(true))
    );
    // bool ⇒ bool
    assert_eq!(
        bool_eval(
            BoolStaticCon::Implies,
            &[KindValue::Bool(true), KindValue::Bool(false)]
        ),
        Some(KindValue::Bool(false))
    );
    assert_eq!(
        int_eval(IntStaticCon::Sub, &[two, three]),
        Some(KindValue::Index(IntKindT(-1)))
    );
    assert_eq!(
        int_eval(IntStaticCon::Mul(4), &[three]),
        Some(KindValue::Index(IntKindT(12)))
    );
    // the truth tables, for (p, q) = (0, 0), (0, 1), (1, 0), (1, 1)
    for (con, table) in [
        (BoolStaticCon::And, [false, false, false, true]),
        (BoolStaticCon::Or, [false, true, true, true]),
        (BoolStaticCon::Implies, [true, true, false, true]),
        (
            BoolStaticCon::Equal(BaseKind::Bool),
            [true, false, false, true],
        ),
    ] {
        for (row, expected) in table.into_iter().enumerate() {
            let args = [KindValue::Bool(row >= 2), KindValue::Bool(row % 2 == 1)];
            assert_eq!(bool_eval(con, &args), Some(KindValue::Bool(expected)));
        }
    }
    for p in [true, false] {
        assert_eq!(
            bool_eval(BoolStaticCon::Not, &[KindValue::Bool(p)]),
            Some(KindValue::Bool(!p))
        );
    }
    // overflow, and types, don't fold
    let max = KindValue::Index(IntKindT(i64::MAX));
    let min = KindValue::Index(IntKindT(i64::MIN));
    assert_eq!(int_eval(IntStaticCon::Add, &[max, two]), None);
    assert_eq!(int_eval(IntStaticCon::Sub, &[min, two]), None);
    assert_eq!(int_eval(IntStaticCon::Mul(2), &[max]), None);
    assert_eq!(int_eval(IntStaticCon::IntOf, &[two]), None);
}

#[test]
fn eval_matches_signatures() {
    let (two, three) = (KindValue::Index(IntKindT(2)), KindValue::Index(IntKindT(3)));
    let (yes, no) = (KindValue::Bool(true), KindValue::Bool(false));
    for con in [IntStaticCon::Add, IntStaticCon::Sub, IntStaticCon::Geq] {
        assert_eval_matches_signature::<IntKind, _>(&con, &[two, three]);
    }
    assert_eval_matches_signature::<IntKind, _>(&IntStaticCon::Mul(4), &[three]);
    assert_eval_matches_signature::<IntKind, _>(&IntStaticCon::IntOf, &[three]);
    for con in [
        BoolStaticCon::And,
        BoolStaticCon::Or,
        BoolStaticCon::Implies,
    ] {
        assert_eval_matches_signature::<IntKind, _>(&con, &[yes, no]);
    }
    assert_eval_matches_signature::<IntKind, _>(&BoolStaticCon::Not, &[yes]);
    assert_eval_matches_signature::<IntKind, _>(&BoolStaticCon::BoolOf, &[no]);
    assert_eval_matches_signature::<IntKind, _>(
        &BoolStaticCon::Equal(BaseKind::Index(IntKind)),
        &[two, three],
    );
    assert_eval_matches_signature::<IntKind, _>(&BoolStaticCon::Equal(BaseKind::Bool), &[yes, no]);
    assert_eval_matches_signature::<IntKind, _>(&UnitStaticCon, &[]);
}

#[test]
#[should_panic(expected = "takes a list of kind `[type]`")]
fn eval_check_rejects_constructors_that_take_a_list() {
    let yes = KindValue::Bool(true);
    assert_eval_matches_signature::<IntKind, _>(&TestCon::Tuple, &[yes]);
}

#[test]
fn constructors_with_wrong_eval_arity_return_none() {
    let add = IntStaticCon::<IntKind>::Add;
    let int = KindValue::Index(IntKindT(1));
    assert_eq!(add.eval(&[int]), None);
    assert_eq!(add.eval(&[int, int, int]), None);

    let not = BoolStaticCon::<IntKind>::Not;
    let yes = KindValue::Bool(true);
    assert_eq!(not.eval(&[]), None);
    assert_eq!(not.eval(&[yes, yes]), None);
}

#[test]
fn boolean_constructors_with_wrong_argument_kinds_return_none() {
    use BoolStaticCon::*;
    let (no, one) = (KindValue::Bool(false), KindValue::Index(IntKindT(1)));
    let (eq_int, eq_bool) = (Equal(BaseKind::Index(IntKind)), Equal(BaseKind::Bool));
    for con in [And, Or, Implies, eq_int, eq_bool] {
        assert_eq!(con.eval(&[no, one]), None, "{con}");
        assert_eq!(con.eval(&[one, no]), None, "{con}");
    }
    assert_eq!(eq_int.eval(&[no, no]), None);
    assert_eq!(eq_bool.eval(&[one, one]), None);
}
