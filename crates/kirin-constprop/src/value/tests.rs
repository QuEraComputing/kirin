use kirin_arith::{ArithValue, CheckedDiv, CheckedRem};
use kirin_bitwise::{CheckedShl, CheckedShr};
use kirin_cmp::CompareValue;
use kirin_interpreter::{BranchCondition, HasProductValue};
use kirin_ir::{Lattice, Product};
use kirin_test_utils::lattice::assert_finite_lattice_laws;

use super::ConstPropValue;

type Value = ConstPropValue<i64, &'static str, &'static str>;

#[test]
fn scalar_constants_join_to_top_when_they_disagree() {
    assert_eq!(Value::Const(7).join(&Value::Const(7)), Value::Const(7));
    assert_eq!(Value::Const(7).join(&Value::Const(9)), Value::Top);
    assert_eq!(Value::Bottom.join(&Value::Const(7)), Value::Const(7));
}

#[test]
fn partial_tuples_join_per_element_when_shapes_match() {
    let lhs = Value::tuple(Product::from_vec(vec![Value::Const(1), Value::Const(2)]));
    let rhs = Value::tuple(Product::from_vec(vec![Value::Const(1), Value::Const(3)]));
    let joined = Value::tuple(Product::from_vec(vec![Value::Const(1), Value::Top]));

    assert_eq!(lhs.join(&rhs), joined);
}

#[test]
fn partial_tuples_join_to_top_when_arity_differs() {
    let lhs = Value::tuple(Product::from_vec(vec![Value::Const(1)]));
    let rhs = Value::tuple(Product::from_vec(vec![Value::Const(1), Value::Const(2)]));

    assert_eq!(lhs.join(&rhs), Value::Top);
    assert_eq!(lhs.meet(&rhs), Value::Bottom);
}

#[test]
fn partial_structs_join_per_field_when_shapes_match() {
    let lhs = Value::struct_value(
        "point",
        vec![("x", Value::Const(1)), ("y", Value::Const(2))],
    );
    let rhs = Value::struct_value(
        "point",
        vec![("x", Value::Const(1)), ("y", Value::Const(3))],
    );
    let joined = Value::struct_value("point", vec![("x", Value::Const(1)), ("y", Value::Top)]);

    assert_eq!(lhs.join(&rhs), joined);
}

#[test]
fn partial_structs_join_to_top_when_shapes_differ() {
    let point = Value::struct_value("point", vec![("x", Value::Const(1))]);
    let size = Value::struct_value("size", vec![("x", Value::Const(1))]);

    assert_eq!(point.join(&size), Value::Top);
    assert_eq!(point.meet(&size), Value::Bottom);
}

#[test]
fn value_domain_satisfies_lattice_laws() {
    assert_finite_lattice_laws(&[
        Value::Bottom,
        Value::Const(1),
        Value::Const(2),
        Value::tuple(Product::from_vec(vec![Value::Const(1), Value::Const(2)])),
        Value::tuple(Product::from_vec(vec![Value::Const(1), Value::Top])),
        Value::struct_value(
            "point",
            vec![("x", Value::Const(1)), ("y", Value::Const(2))],
        ),
        Value::struct_value("point", vec![("x", Value::Const(1)), ("y", Value::Top)]),
        Value::Top,
    ]);
}

#[test]
fn product_capability_uses_partial_tuple_internally() {
    let value = Value::from_product(Product::from_vec(vec![Value::Const(1), Value::Top]));

    assert!(matches!(value, Value::PartialTuple(_)));
    assert_eq!(value.as_product().map(Product::len), Some(2));
}

#[test]
fn scalar_ops_preserve_constants_and_lift_unknowns() {
    assert_eq!(Value::Const(2) + Value::Const(3), Value::Const(5));
    assert_eq!(Value::Const(2) * Value::Top, Value::Top);
    assert_eq!(Value::Bottom - Value::Const(3), Value::Bottom);
    assert_eq!(
        Value::Const(6).checked_div(Value::Const(3)),
        Some(Value::Const(2))
    );
    assert_eq!(
        Value::Const(6).checked_rem(Value::Const(4)),
        Some(Value::Const(2))
    );
    assert_eq!(
        Value::Const(1).checked_shl(Value::Const(3)),
        Some(Value::Const(8))
    );
    assert_eq!(
        Value::Const(8).checked_shr(Value::Const(1)),
        Some(Value::Const(4))
    );
}

#[test]
fn checked_integer_div_rem_with_known_divisors() {
    for (dividend, divisor, expected) in [
        (Value::Top, 0, None),
        (Value::Top, -1, Some(Value::Top)),
        (Value::Bottom, 0, Some(Value::Bottom)),
    ] {
        assert_eq!(
            dividend.clone().checked_div(Value::Const(divisor)),
            expected
        );
        assert_eq!(dividend.checked_rem(Value::Const(divisor)), expected);
    }
}

#[test]
fn checked_float_div_rem_with_zero_divisors() {
    type Float = ConstPropValue<f64>;

    for divisor in [0.0, -0.0] {
        assert_eq!(
            Float::Top.checked_div(Float::Const(divisor)),
            Some(Float::Top)
        );
        assert_eq!(
            Float::Top.checked_rem(Float::Const(divisor)),
            Some(Float::Top)
        );
    }
}

#[test]
fn fixed_point_division_with_unknown_dividend_stays_top() {
    // The stored integer is scaled by 1/128, so 0.5 is representable but 1 is not.
    #[derive(Debug, PartialEq)]
    struct Fixed(i8);

    impl CheckedDiv for Fixed {
        fn checked_div(self, rhs: Self) -> Option<Self> {
            let quotient = (i16::from(self.0) * 128).checked_div(i16::from(rhs.0))?;
            i8::try_from(quotient).ok().map(Self)
        }
    }

    type Fact = ConstPropValue<Fixed>;

    assert_eq!(Fixed(64).checked_div(Fixed(64)), None);
    assert_eq!(Fixed(0).checked_div(Fixed(64)), Some(Fixed(0)));
    assert_eq!(
        Fact::Top.checked_div(Fact::Const(Fixed(64))),
        Some(Fact::Top)
    );
}

#[test]
fn scalar_arithmetic_overflow_becomes_unknown() {
    assert_eq!(Value::Const(i64::MAX) + Value::Const(1), Value::Top);
    assert_eq!(Value::Const(i64::MIN) - Value::Const(1), Value::Top);
    assert_eq!(Value::Const(i64::MAX) * Value::Const(2), Value::Top);
    assert_eq!(-Value::Const(i64::MIN), Value::Top);

    assert_eq!(Value::Const(7) - Value::Const(2), Value::Const(5));
    assert_eq!(-Value::Const(7), Value::Const(-7));
    assert_eq!(-Value::Bottom, Value::Bottom);
    assert_eq!(-Value::Top, Value::Top);
}

#[test]
fn non_i64_integer_literals_are_unknown() {
    assert_eq!(Value::from(ArithValue::I32(5)), Value::Top);
    assert_eq!(Value::from(ArithValue::U64(5)), Value::Top);
}

#[test]
fn scalar_comparison_and_control_flow_traits_match_toy_constprop() {
    assert_eq!(Value::Const(2).cmp_lt(&Value::Const(3)), Value::Const(1));
    assert_eq!(Value::Const(0).is_truthy(), Some(false));
    assert_eq!(Value::Top.is_truthy(), None);
}
