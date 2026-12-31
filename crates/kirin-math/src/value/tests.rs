use super::MathValue;
use crate::constants;

macro_rules! check_width {
    ($test:ident, $float:ident) => {
        #[test]
        fn $test() {
            use constants::$float::{E, PI, TAU};
            let tiny = $float::from_bits(1);
            let max = $float::MAX;
            let infinity = $float::INFINITY;
            let nan = $float::NAN;
            let values = [0.0, -0.0, tiny, -tiny, max, -max, infinity, -infinity, nan];

            for a in values {
                macro_rules! valid {
                    ($op:ident) => {
                        assert!(MathValue::$op(a).is_some(), "{}({a:?})", stringify!($op));
                    };
                }
                valid!(sin);
                valid!(cos);
                valid!(tan);
                valid!(asin);
                valid!(acos);
                valid!(atan);
                valid!(sinh);
                valid!(cosh);
                valid!(tanh);
                valid!(asinh);
                valid!(atanh);
                valid!(exp);
                valid!(expm1);
                valid!(log10);
                valid!(log2);
                valid!(log1p);
                valid!(sqrt);
                valid!(ceil);
                valid!(floor);
                valid!(trunc);
                valid!(fabs);
                valid!(erf);
                valid!(erfc);
                valid!(gamma);
                valid!(lgamma);
                valid!(degrees);
                valid!(radians);
                valid!(ulp);
                assert_eq!(a.isfinite(), Some(a.is_finite()));
                assert_eq!(a.isinf(), Some(a.is_infinite()));
                assert_eq!(a.isnan(), Some(a.is_nan()));

                for b in values {
                    for op in [
                        <$float as MathValue>::atan2,
                        <$float as MathValue>::log,
                        <$float as MathValue>::pow,
                        <$float as MathValue>::copysign,
                        <$float as MathValue>::fmod,
                        <$float as MathValue>::remainder,
                    ] {
                        assert!(op(a, b).is_some());
                    }
                }
            }

            assert_eq!(TAU, 2.0 * PI);
            assert!((<$float as MathValue>::exp(1.0).unwrap() - E).abs() <= 2.0 * $float::EPSILON);
            assert!(<$float as MathValue>::sqrt(-1.0).unwrap().is_nan());
            assert!(<$float as MathValue>::asin(2.0).unwrap().is_nan());
            assert!(<$float as MathValue>::pow(-1.0, 0.5).unwrap().is_nan());
            assert_eq!(<$float as MathValue>::exp(1000.0).unwrap(), infinity);
            assert_eq!(<$float as MathValue>::log2(0.0).unwrap(), -infinity);
            assert_eq!(<$float as MathValue>::atanh(1.0).unwrap(), infinity);
            assert_eq!(<$float as MathValue>::fmod(7.0, 2.0).unwrap(), 1.0);
            assert_eq!(<$float as MathValue>::remainder(7.0, 2.0).unwrap(), -1.0);
            assert_eq!(<$float as MathValue>::remainder(5.0, 2.0).unwrap(), 1.0);
            assert_eq!(<$float as MathValue>::copysign(2.0, -0.0).unwrap(), -2.0);
            assert!(
                <$float as MathValue>::sqrt(-0.0)
                    .unwrap()
                    .is_sign_negative()
            );
            assert!(
                <$float as MathValue>::fabs(-0.0)
                    .unwrap()
                    .is_sign_positive()
            );
            assert_eq!(<$float as MathValue>::ulp(-0.0).unwrap(), tiny);
            assert_eq!(<$float as MathValue>::ulp(-tiny).unwrap(), tiny);
            assert_eq!(<$float as MathValue>::ulp(-1.0).unwrap(), $float::EPSILON);
            assert_eq!(
                <$float as MathValue>::ulp(-max).unwrap(),
                max - max.next_down()
            );
            assert_eq!(<$float as MathValue>::ulp(-infinity).unwrap(), infinity);
            assert!(<$float as MathValue>::ulp(nan).unwrap().is_nan());
        }
    };
}

check_width!(single_precision, f32);
check_width!(double_precision, f64);
