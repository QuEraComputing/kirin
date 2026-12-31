//! Equality of literals whose kind decides when they are equal.

use std::fmt;

use kirin_types::{
    BaseKind, BoolStaticCon, IndexKind, KindValue, StaticSig, StaticTerm, StaticTermId, Statics,
};

/// `float`: numbers that are equal up to a rounding error of 1e-9. From 1e6
/// on, equality isn't decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct FloatKind;

/// The bits of an `f64`, so that identity and hashing are exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Float(u64);

impl From<f64> for Float {
    fn from(value: f64) -> Self {
        Self(value.to_bits())
    }
}

impl fmt::Display for Float {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f64::from_bits(self.0).fmt(f)
    }
}

impl IndexKind for FloatKind {
    type T = Float;

    fn kind_of(_: &Float) -> Self {
        Self
    }

    fn name(&self) -> &'static str {
        "float"
    }

    fn literals_equal(a: &Float, b: &Float) -> Option<bool> {
        let (a, b) = (f64::from_bits(a.0), f64::from_bits(b.0));
        (a.abs().max(b.abs()) < 1e6).then(|| (a - b).abs() <= 1e-9)
    }
}

type FloatStatics = Statics<FloatKind, BoolStaticCon<FloatKind>>;

const EQUAL: BoolStaticCon<FloatKind> = BoolStaticCon::Equal(BaseKind::Index(FloatKind));

fn lit(statics: &mut FloatStatics, value: f64) -> StaticTermId {
    statics.alloc(StaticTerm::Lit(KindValue::Index(value.into())))
}

#[test]
fn a_kind_decides_when_its_literals_are_equal() {
    let mut statics = FloatStatics::default();
    for (a, b, reduced) in [
        (0.1 + 0.2, 0.3, "true"),
        (0.3, 0.1 + 0.2, "true"),
        (0.3, 0.4, "false"),
        // undecided, so the equation stays as it is
        (1e6, 1.0, "=(1000000, 1)"),
    ] {
        let args = vec![lit(&mut statics, a), lit(&mut statics, b)];
        let equation = statics.alloc(StaticTerm::Constructor(EQUAL, args));
        let term = statics.reduce(equation).unwrap();
        assert_eq!(statics.display(term, 0).to_string(), reduced, "{a} = {b}");
    }
}

#[test]
fn equal_literals_with_different_values_stay_different_terms() {
    let mut statics = FloatStatics::default();
    let (sum, literal) = (lit(&mut statics, 0.1 + 0.2), lit(&mut statics, 0.3));
    assert!(!statics.term_eq(sum, literal));
}

#[test]
fn equality_at_bool_does_not_ask_the_index_kind() {
    let equal = BoolStaticCon::<FloatKind>::Equal(BaseKind::Bool);
    let (yes, no) = (KindValue::Bool(true), KindValue::Bool(false));
    assert_eq!(equal.eval(&[yes, yes]), Some(yes));
    assert_eq!(equal.eval(&[yes, no]), Some(no));
}
