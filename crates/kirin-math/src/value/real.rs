use super::MathValue;

macro_rules! unary {
    ($name:ident, $op:path) => {
        fn $name(self) -> Option<Self> {
            Some($op(self))
        }
    };
    ($name:ident) => {
        unary!($name, Self::$name);
    };
}

macro_rules! binary {
    ($name:ident, $op:path) => {
        fn $name(self, rhs: Self) -> Option<Self> {
            Some($op(self, rhs))
        }
    };
}

macro_rules! impl_math_value {
    ($float:ident, $remainder:ident, $erf:ident, $erfc:ident, $tgamma:ident, $lgamma:ident) => {
        impl MathValue for $float {
            type Bool = bool;

            unary!(sin);
            unary!(cos);
            unary!(tan);
            unary!(asin);
            unary!(acos);
            unary!(atan);
            binary!(atan2, $float::atan2);
            unary!(sinh);
            unary!(cosh);
            unary!(tanh);
            unary!(asinh);
            unary!(atanh);
            unary!(exp);
            unary!(expm1, $float::exp_m1);
            binary!(log, $float::log);
            unary!(log10);
            unary!(log2);
            unary!(log1p, $float::ln_1p);
            binary!(pow, $float::powf);
            unary!(sqrt);
            unary!(ceil);
            unary!(floor);
            unary!(trunc);
            unary!(fabs, $float::abs);
            binary!(copysign, $float::copysign);
            binary!(fmod, std::ops::Rem::rem);
            binary!(remainder, libm::$remainder);
            unary!(erf, libm::$erf);
            unary!(erfc, libm::$erfc);
            unary!(gamma, libm::$tgamma);
            unary!(lgamma, libm::$lgamma);
            unary!(degrees, $float::to_degrees);
            unary!(radians, $float::to_radians);

            fn isfinite(self) -> Option<Self::Bool> {
                Some(self.is_finite())
            }

            fn isinf(self) -> Option<Self::Bool> {
                Some(self.is_infinite())
            }

            fn isnan(self) -> Option<Self::Bool> {
                Some(self.is_nan())
            }

            fn ulp(self) -> Option<Self> {
                let x = self.abs();
                Some(if !x.is_finite() {
                    x
                } else if x.next_up().is_infinite() {
                    x - x.next_down()
                } else {
                    x.next_up() - x
                })
            }
        }
    };
}

impl_math_value!(f32, remainderf, erff, erfcf, tgammaf, lgammaf);
impl_math_value!(f64, remainder, erf, erfc, tgamma, lgamma);
