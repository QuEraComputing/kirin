use super::MathValue;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RealValue {
    F32(f32),
    F64(f64),
    Bool(bool),
}

macro_rules! unary {
    ($name:ident, $f32:path, $f64:path) => {
        fn $name(self) -> Option<Self> {
            match self {
                Self::F32(x) => Some(Self::F32($f32(x))),
                Self::F64(x) => Some(Self::F64($f64(x))),
                Self::Bool(_) => None,
            }
        }
    };
    ($name:ident) => {
        unary!($name, f32::$name, f64::$name);
    };
}

macro_rules! binary {
    ($name:ident, $f32:path, $f64:path) => {
        fn $name(self, rhs: Self) -> Option<Self> {
            match (self, rhs) {
                (Self::F32(a), Self::F32(b)) => Some(Self::F32($f32(a, b))),
                (Self::F64(a), Self::F64(b)) => Some(Self::F64($f64(a, b))),
                _ => None,
            }
        }
    };
}

macro_rules! predicate {
    ($name:ident, $method:ident) => {
        fn $name(self) -> Option<Self> {
            match self {
                Self::F32(x) => Some(Self::Bool(x.$method())),
                Self::F64(x) => Some(Self::Bool(x.$method())),
                Self::Bool(_) => None,
            }
        }
    };
}

impl MathValue for RealValue {
    unary!(sin);
    unary!(cos);
    unary!(tan);
    unary!(asin);
    unary!(acos);
    unary!(atan);
    binary!(atan2, f32::atan2, f64::atan2);
    unary!(sinh);
    unary!(cosh);
    unary!(tanh);
    unary!(asinh);
    unary!(atanh);
    unary!(exp);
    unary!(expm1, f32::exp_m1, f64::exp_m1);
    binary!(log, f32::log, f64::log);
    unary!(log10);
    unary!(log2);
    unary!(log1p, f32::ln_1p, f64::ln_1p);
    binary!(pow, f32::powf, f64::powf);
    unary!(sqrt);
    unary!(ceil);
    unary!(floor);
    unary!(trunc);
    unary!(fabs, f32::abs, f64::abs);
    binary!(copysign, f32::copysign, f64::copysign);
    binary!(fmod, std::ops::Rem::rem, std::ops::Rem::rem);
    binary!(remainder, libm::remainderf, libm::remainder);
    unary!(erf, libm::erff, libm::erf);
    unary!(erfc, libm::erfcf, libm::erfc);
    unary!(gamma, libm::tgammaf, libm::tgamma);
    unary!(lgamma, libm::lgammaf, libm::lgamma);
    unary!(degrees, f32::to_degrees, f64::to_degrees);
    unary!(radians, f32::to_radians, f64::to_radians);
    predicate!(isfinite, is_finite);
    predicate!(isinf, is_infinite);
    predicate!(isnan, is_nan);

    fn ulp(self) -> Option<Self> {
        macro_rules! spacing {
            ($value:expr) => {{
                let x = $value.abs();
                if !x.is_finite() {
                    x
                } else if x.next_up().is_infinite() {
                    x - x.next_down()
                } else {
                    x.next_up() - x
                }
            }};
        }
        match self {
            Self::F32(x) => Some(Self::F32(spacing!(x))),
            Self::F64(x) => Some(Self::F64(spacing!(x))),
            Self::Bool(_) => None,
        }
    }
}
