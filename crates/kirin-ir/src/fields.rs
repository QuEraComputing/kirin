use crate::{ResultValue, SSAValue};

/// A Dialect Statement's argument and result fields. They are specified as
/// either `Single` values, or as `Vec` or `Option` which could be a
/// variable `Multiple` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueField<'a, V> {
    Single(&'a V),
    Multiple(&'a [V]),
}

impl<'a, V> ValueField<'a, V> {
    /// The field's values: one for [`Single`](Self::Single), any number for
    /// [`Multiple`](Self::Multiple). Concatenating the values of a
    /// statement's fields gives its flattened arguments or results.
    pub fn values(&self) -> &'a [V] {
        match *self {
            Self::Single(value) => std::slice::from_ref(value),
            Self::Multiple(values) => values,
        }
    }
}

/// Retrieve's a Dialect Statement's arguments and results without flattening
/// them. `Vec` operand/result fields are given as [`ValueField::Multiple`],
/// as well as `Option` fields. Other single value fields are returned as
/// [`ValueField::Single`].
pub trait HasValueFields {
    fn argument_fields(&self) -> Vec<ValueField<'_, SSAValue>>;
    fn result_fields(&self) -> Vec<ValueField<'_, ResultValue>>;
}
