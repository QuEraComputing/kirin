/// Scalar operations on interpreter values. Invalid operands return `None`.
///
/// Every operation defaults to `None`, so a value domain implements only the
/// operations it supports. The interpreter reports an operation that returns
/// `None` as [`MathTypeMismatch`](crate::interpreter::MathTypeMismatch).
pub trait MathValue: Sized {
    type Bool;

    fn sin(self) -> Option<Self> {
        None
    }
    fn cos(self) -> Option<Self> {
        None
    }
    fn tan(self) -> Option<Self> {
        None
    }
    fn asin(self) -> Option<Self> {
        None
    }
    fn acos(self) -> Option<Self> {
        None
    }
    fn atan(self) -> Option<Self> {
        None
    }
    fn atan2(self, _x: Self) -> Option<Self> {
        None
    }
    fn sinh(self) -> Option<Self> {
        None
    }
    fn cosh(self) -> Option<Self> {
        None
    }
    fn tanh(self) -> Option<Self> {
        None
    }
    fn asinh(self) -> Option<Self> {
        None
    }
    fn atanh(self) -> Option<Self> {
        None
    }
    fn exp(self) -> Option<Self> {
        None
    }
    fn expm1(self) -> Option<Self> {
        None
    }
    fn log(self, _base: Self) -> Option<Self> {
        None
    }
    fn log10(self) -> Option<Self> {
        None
    }
    fn log2(self) -> Option<Self> {
        None
    }
    fn log1p(self) -> Option<Self> {
        None
    }
    fn pow(self, _y: Self) -> Option<Self> {
        None
    }
    fn sqrt(self) -> Option<Self> {
        None
    }
    fn ceil(self) -> Option<Self> {
        None
    }
    fn floor(self) -> Option<Self> {
        None
    }
    fn trunc(self) -> Option<Self> {
        None
    }
    fn fabs(self) -> Option<Self> {
        None
    }
    fn copysign(self, _y: Self) -> Option<Self> {
        None
    }
    fn fmod(self, _y: Self) -> Option<Self> {
        None
    }
    fn remainder(self, _y: Self) -> Option<Self> {
        None
    }
    fn erf(self) -> Option<Self> {
        None
    }
    fn erfc(self) -> Option<Self> {
        None
    }
    fn gamma(self) -> Option<Self> {
        None
    }
    fn lgamma(self) -> Option<Self> {
        None
    }
    fn degrees(self) -> Option<Self> {
        None
    }
    fn radians(self) -> Option<Self> {
        None
    }
    fn isfinite(self) -> Option<Self::Bool> {
        None
    }
    fn isinf(self) -> Option<Self::Bool> {
        None
    }
    fn isnan(self) -> Option<Self::Bool> {
        None
    }
    fn ulp(self) -> Option<Self> {
        None
    }
}
