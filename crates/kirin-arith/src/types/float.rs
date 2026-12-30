use super::{ArithConversionError, ArithValue};

impl TryFrom<ArithValue> for f32 {
    type Error = ArithConversionError;

    fn try_from(value: ArithValue) -> Result<Self, Self::Error> {
        match value {
            ArithValue::F32(x) => Ok(x),
            ArithValue::F64(x) if f64::from(x as f32).to_bits() == x.to_bits() => Ok(x as f32),
            _ => Err(ArithConversionError {
                value: format!("{value:?}"),
            }),
        }
    }
}

impl TryFrom<ArithValue> for f64 {
    type Error = ArithConversionError;

    fn try_from(value: ArithValue) -> Result<Self, Self::Error> {
        match value {
            ArithValue::F64(x) => Ok(x),
            ArithValue::F32(x) => Ok(x.into()),
            _ => Err(ArithConversionError {
                value: format!("{value:?}"),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_width_preserves_bits() {
        for x in [-0.0, f32::INFINITY, f32::from_bits(0x7fc0_0123)] {
            assert_eq!(
                f32::try_from(ArithValue::F32(x)).unwrap().to_bits(),
                x.to_bits()
            );
        }
        for x in [
            -0.0,
            f64::NEG_INFINITY,
            f64::from_bits(0x7ff8_0000_0000_0123),
        ] {
            assert_eq!(
                f64::try_from(ArithValue::F64(x)).unwrap().to_bits(),
                x.to_bits()
            );
        }
    }

    #[test]
    fn accepts_exact_float_conversions() {
        assert_eq!(f64::try_from(ArithValue::F32(1.5)), Ok(1.5));
        assert_eq!(f32::try_from(ArithValue::F64(1.5)), Ok(1.5));
        for x in [0.1, f64::MAX, f64::MIN_POSITIVE] {
            assert!(f32::try_from(ArithValue::F64(x)).is_err());
        }
    }

    #[test]
    fn rejects_integer_variants() {
        assert!(f32::try_from(ArithValue::I64(1)).is_err());
        assert!(f64::try_from(ArithValue::U64(1)).is_err());
    }
}
