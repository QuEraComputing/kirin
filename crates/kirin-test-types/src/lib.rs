mod label;
#[cfg(feature = "array")]
mod ranked_type;
mod simple_type;
#[cfg(feature = "struct-test")]
mod struct_test;
mod unit_type;
mod value;

pub use label::Label;
#[cfg(feature = "array")]
pub use ranked_type::RankedType;
pub use simple_type::SimpleType;
#[cfg(feature = "struct-test")]
pub use struct_test::{StructConstValue, StructTestType, StructTestValue};
pub use unit_type::UnitType;
pub use value::Value;

#[cfg(feature = "array-language")]
mod array;
#[cfg(feature = "array-language")]
pub use array::{ArrayTestType, ArrayTestValue};

#[cfg(feature = "point-array")]
mod point_array;
#[cfg(feature = "point-array")]
pub use point_array::{PointArrayElement, PointArrayType, PointArrayValue};
