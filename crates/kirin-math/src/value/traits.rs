/// Scalar operations on interpreter values. Invalid operands return `None`.
pub trait MathValue: Sized {
    type Bool;

    fn sin(self) -> Option<Self>;
    fn cos(self) -> Option<Self>;
    fn tan(self) -> Option<Self>;
    fn asin(self) -> Option<Self>;
    fn acos(self) -> Option<Self>;
    fn atan(self) -> Option<Self>;
    fn atan2(self, x: Self) -> Option<Self>;
    fn sinh(self) -> Option<Self>;
    fn cosh(self) -> Option<Self>;
    fn tanh(self) -> Option<Self>;
    fn asinh(self) -> Option<Self>;
    fn atanh(self) -> Option<Self>;
    fn exp(self) -> Option<Self>;
    fn expm1(self) -> Option<Self>;
    fn log(self, base: Self) -> Option<Self>;
    fn log10(self) -> Option<Self>;
    fn log2(self) -> Option<Self>;
    fn log1p(self) -> Option<Self>;
    fn pow(self, y: Self) -> Option<Self>;
    fn sqrt(self) -> Option<Self>;
    fn ceil(self) -> Option<Self>;
    fn floor(self) -> Option<Self>;
    fn trunc(self) -> Option<Self>;
    fn fabs(self) -> Option<Self>;
    fn copysign(self, y: Self) -> Option<Self>;
    fn fmod(self, y: Self) -> Option<Self>;
    fn remainder(self, y: Self) -> Option<Self>;
    fn erf(self) -> Option<Self>;
    fn erfc(self) -> Option<Self>;
    fn gamma(self) -> Option<Self>;
    fn lgamma(self) -> Option<Self>;
    fn degrees(self) -> Option<Self>;
    fn radians(self) -> Option<Self>;
    fn isfinite(self) -> Option<Self::Bool>;
    fn isinf(self) -> Option<Self::Bool>;
    fn isnan(self) -> Option<Self::Bool>;
    fn ulp(self) -> Option<Self>;
}
