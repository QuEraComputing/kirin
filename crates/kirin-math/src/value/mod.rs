#[cfg(feature = "libm")]
mod real;
mod traits;

#[cfg(all(test, feature = "libm"))]
mod tests;

pub use traits::MathValue;
