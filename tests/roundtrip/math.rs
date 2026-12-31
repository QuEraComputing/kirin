use kirin::prelude::*;
use kirin_math::Math;
use kirin_test_languages::SimpleType;
use kirin_test_utils::roundtrip;

type M = Math<SimpleType>;

#[test]
fn math_constants_build_as_ir_constants() {
    use kirin_arith::{ArithType, ArithValue};
    use kirin_constant::Constant;
    use kirin_math::constants;

    type C = Constant<ArithValue, ArithType>;
    let cases = [
        (ArithValue::F32(constants::f32::PI), ArithType::F32),
        (ArithValue::F32(constants::f32::E), ArithType::F32),
        (ArithValue::F32(constants::f32::TAU), ArithType::F32),
        (ArithValue::F64(constants::f64::PI), ArithType::F64),
        (ArithValue::F64(constants::f64::E), ArithType::F64),
        (ArithValue::F64(constants::f64::TAU), ArithType::F64),
    ];

    for (value, ty) in cases {
        let mut builder = BuilderStageInfo::<C>::default();
        let stmt = C::new(&mut builder, value.clone());
        let stage = builder.finalize().unwrap();

        let op = stmt.id.expect_info(&stage).definition();
        assert!(op.is_constant());
        assert_eq!(op.value, value);
        let result = SSAValue::from(stmt.result);
        assert_eq!(*result.expect_info(&stage).ty(), ty);
    }
}

#[test]
fn scalar_operations() {
    let operands = [("x", SimpleType::F64), ("y", SimpleType::F64)];
    let mut builder = BuilderStageInfo::<M>::default();
    let block = builder.block().new();
    let [x, y] = [0, 1].map(|i| {
        builder
            .ssa()
            .ty(SimpleType::F64)
            .kind(BuilderSSAKind::BlockArgument(block, i))
            .new()
    });
    let mut cases = Vec::new();
    macro_rules! check {
        ($build:ident, $name:literal, $ty:literal, $($arg:ident),+) => {{
            let built = M::$build(&mut builder, $($arg),+);
            let args = [$(concat!("%", stringify!($arg))),+].join(", ");
            let input = format!("%r = {} {} -> {}", $name, args, $ty);
            cases.push((built.id, built.result, vec![$($arg),+], input));
        }};
    }
    check!(op_sin, "sin", "f64", x);
    check!(op_cos, "cos", "f64", x);
    check!(op_tan, "tan", "f64", x);
    check!(op_asin, "asin", "f64", x);
    check!(op_acos, "acos", "f64", x);
    check!(op_atan, "atan", "f64", x);
    check!(op_atan2, "atan2", "f64", y, x);
    check!(op_sinh, "sinh", "f64", x);
    check!(op_cosh, "cosh", "f64", x);
    check!(op_tanh, "tanh", "f64", x);
    check!(op_asinh, "asinh", "f64", x);
    check!(op_atanh, "atanh", "f64", x);
    check!(op_exp, "exp", "f64", x);
    check!(op_expm1, "expm1", "f64", x);
    check!(op_log, "log", "f64", x, y);
    check!(op_log10, "log10", "f64", x);
    check!(op_log2, "log2", "f64", x);
    check!(op_log1p, "log1p", "f64", x);
    check!(op_pow, "pow", "f64", x, y);
    check!(op_sqrt, "sqrt", "f64", x);
    check!(op_ceil, "ceil", "f64", x);
    check!(op_floor, "floor", "f64", x);
    check!(op_trunc, "trunc", "f64", x);
    check!(op_fabs, "fabs", "f64", x);
    check!(op_copysign, "copysign", "f64", x, y);
    check!(op_fmod, "fmod", "f64", x, y);
    check!(op_remainder, "remainder", "f64", x, y);
    check!(op_erf, "erf", "f64", x);
    check!(op_erfc, "erfc", "f64", x);
    check!(op_gamma, "gamma", "f64", x);
    check!(op_lgamma, "lgamma", "f64", x);
    check!(op_degrees, "degrees", "f64", x);
    check!(op_radians, "radians", "f64", x);
    check!(op_isfinite, "isfinite", "bool", x);
    check!(op_isinf, "isinf", "bool", x);
    check!(op_isnan, "isnan", "bool", x);
    check!(op_ulp, "ulp", "f64", x);

    let built = builder.finalize().unwrap();
    for (id, result, args, input) in cases {
        let op = id.expect_info(&built).definition();
        assert_eq!(op.arguments().copied().collect::<Vec<_>>(), args);
        assert_eq!(
            *SSAValue::from(result).expect_info(&built).ty(),
            SimpleType::Bottom
        );
        roundtrip::assert_statement_roundtrip::<M>(&input, &operands);
        let (stage, stmt) = roundtrip::emit_statement::<M>(&input, &operands);
        let parsed = stmt.expect_info(&stage).definition();
        assert_eq!(std::mem::discriminant(op), std::mem::discriminant(parsed));
        assert!(parsed.is_pure());
        assert!(!parsed.is_speculatable());
        assert_eq!(roundtrip::render_statement::<M>(&stage, stmt).trim(), input);
    }
}

#[test]
fn reject_wrong_arity() {
    for input in ["%r = log %x -> f32", "%r = sin %x, %x -> f32"] {
        assert!(
            roundtrip::try_emit_statement::<M>(input, &[("x", SimpleType::F32)])
                .1
                .is_err()
        );
    }
}
