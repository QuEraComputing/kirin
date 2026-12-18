use super::{MathValue, RealValue};
use crate::constants;
use RealValue::{Bool, F32, F64};

macro_rules! check_width {
    ($test:ident, $float:ident, $value:ident) => {
        #[test]
        fn $test() {
            use constants::$float::{E, PI, TAU};
            let tiny = $float::from_bits(1);
            let max = $float::MAX;
            let infinity = $float::INFINITY;
            let nan = $float::NAN;
            let values = [0.0, -0.0, tiny, -tiny, max, -max, infinity, -infinity, nan];

            for a in values.map($value) {
                macro_rules! valid {
                    ($op:ident) => {
                        assert!(a.$op().is_some(), "{}({a:?})", stringify!($op));
                        assert_eq!(Bool(true).$op(), None);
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
                valid!(isfinite);
                valid!(isinf);
                valid!(isnan);

                for b in values.map($value) {
                    for op in [
                        RealValue::atan2,
                        RealValue::log,
                        RealValue::pow,
                        RealValue::copysign,
                        RealValue::fmod,
                        RealValue::remainder,
                    ] {
                        assert!(op(a, b).is_some());
                        assert_eq!(op(F32(1.0), F64(1.0)), None);
                        assert_eq!(op(a, Bool(false)), None);
                    }
                }
            }

            let number = |result| match result {
                Some($value(x)) => x,
                other => panic!("unexpected result {other:?}"),
            };
            assert_eq!(TAU, 2.0 * PI);
            assert!((number($value(1.0).exp()) - E).abs() <= 2.0 * $float::EPSILON);
            assert!(number($value(-1.0).sqrt()).is_nan());
            assert!(number($value(2.0).asin()).is_nan());
            assert!(number($value(-1.0).pow($value(0.5))).is_nan());
            assert_eq!(number($value(1000.0).exp()), infinity);
            assert_eq!(number($value(0.0).log2()), -infinity);
            assert_eq!(number($value(1.0).atanh()), infinity);
            assert_eq!(number($value(7.0).fmod($value(2.0))), 1.0);
            assert_eq!(number($value(7.0).remainder($value(2.0))), -1.0);
            assert_eq!(number($value(5.0).remainder($value(2.0))), 1.0);
            assert_eq!(number($value(2.0).copysign($value(-0.0))), -2.0);
            assert!(number($value(-0.0).sqrt()).is_sign_negative());
            assert!(number($value(-0.0).fabs()).is_sign_positive());
            assert_eq!(number($value(-0.0).ulp()), tiny);
            assert_eq!(number($value(-tiny).ulp()), tiny);
            assert_eq!(number($value(-1.0).ulp()), $float::EPSILON);
            assert_eq!(number($value(-max).ulp()), max - max.next_down());
            assert_eq!(number($value(-infinity).ulp()), infinity);
            assert!(number($value(nan).ulp()).is_nan());
            assert_eq!($value(nan).isnan(), Some(Bool(true)));
            assert_eq!($value(-infinity).isinf(), Some(Bool(true)));
            assert_eq!($value(tiny).isfinite(), Some(Bool(true)));
        }
    };
}

check_width!(single_precision, f32, F32);
check_width!(double_precision, f64, F64);
