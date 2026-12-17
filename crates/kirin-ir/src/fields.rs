use crate::{ResultValue, SSAValue};

/// One argument or result field of a Dialect Statement. `Vec` and `Option`
/// fields are [`Multiple`](Self::Multiple): an `Option` holds zero or one
/// values, so a consumer sees it as a list. Any other value field is
/// [`Single`](Self::Single).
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

/// A Dialect Statement's argument fields, one [`ValueField`] per field in
/// declaration order. Flattening them gives
/// [`HasArguments::arguments`](crate::HasArguments::arguments).
pub trait HasArgumentFields<'a> {
    type Iter: Iterator<Item = ValueField<'a, SSAValue>>;
    fn argument_fields(&'a self) -> Self::Iter;
}

/// A Dialect Statement's result fields, one [`ValueField`] per field in
/// declaration order. Flattening them gives
/// [`HasResults::results`](crate::HasResults::results).
pub trait HasResultFields<'a> {
    type Iter: Iterator<Item = ValueField<'a, ResultValue>>;
    fn result_fields(&'a self) -> Self::Iter;
}
