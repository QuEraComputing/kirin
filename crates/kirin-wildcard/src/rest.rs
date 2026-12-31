use kirin::prelude::*;

/// A rest: in a pattern's operand list, stands for zero or more values
/// between the operands before it and those after it. Its result is the
/// operand marking where it is; a list holds at most one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Dialect, PrettyPrint)]
#[chumsky(format = "$rest -> {result:type}")]
#[kirin(builders, type = T)]
pub struct Rest<T: CompileTimeValue> {
    result: ResultValue,
    #[kirin(default)]
    marker: std::marker::PhantomData<T>,
}

impl<T: CompileTimeValue> Rest<T> {
    /// The operand marking where the rest is in its list.
    pub fn result(&self) -> ResultValue {
        self.result
    }
}
