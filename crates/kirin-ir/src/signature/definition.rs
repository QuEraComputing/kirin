/// A function signature parameterized over the type `T` and optional constraints `C`.
///
/// - `params`: the parameter types of the function.
/// - `results`: the types of the values the function returns, one per value.
/// - `constraints`: optional constraint context (e.g., type-variable bindings). Defaults to `()`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Signature<T, C = ()> {
    params: Vec<T>,
    results: Vec<T>,
    constraints: C,
}

impl<T, C> Signature<T, C> {
    /// Creates a new signature with the given parameter types, result types,
    /// and constraints.
    pub fn new(params: Vec<T>, results: Vec<T>, constraints: C) -> Self {
        Signature {
            params,
            results,
            constraints,
        }
    }

    /// Returns the parameter types of the signature.
    pub fn params(&self) -> &[T] {
        &self.params
    }

    /// Returns the result types of the signature, one per returned value.
    pub fn results(&self) -> &[T] {
        &self.results
    }

    /// The result types as written after the parameters: nothing for no
    /// results, ` -> T` for one, and ` -> (T, T, ..)` for two or more. No
    /// result list is written `()`, so a type written `()` reads back as one
    /// result. Two results print the same as one type written `(A, B)`, so a
    /// language with such a type cannot read several results back.
    pub fn display_results(&self) -> impl std::fmt::Display + '_
    where
        T: std::fmt::Display,
    {
        DisplayResults(&self.results)
    }

    /// Returns the constraints of the signature.
    pub fn constraints(&self) -> &C {
        &self.constraints
    }
}

impl<T: std::fmt::Display, C> std::fmt::Display for Signature<T, C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "(")?;
        for (i, param) in self.params.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{}", param)?;
        }
        write!(f, "){}", self.display_results())
    }
}

impl<T: crate::Placeholder> Signature<T> {
    /// Creates a signature with no parameters and one result of placeholder
    /// type.
    ///
    /// Use this when constructing IR before type inference has resolved types.
    pub fn placeholder() -> Self {
        Signature {
            params: Vec::new(),
            results: vec![T::placeholder()],
            constraints: (),
        }
    }
}

/// [`Signature::display_results`].
struct DisplayResults<'a, T>(&'a [T]);

impl<T: std::fmt::Display> std::fmt::Display for DisplayResults<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            [] => return Ok(()),
            [result] => return write!(f, " -> {}", result),
            _ => {}
        }
        write!(f, " -> (")?;
        for (i, result) in self.0.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{}", result)?;
        }
        write!(f, ")")
    }
}
