use std::fmt;

use kirin::parsers::chumsky::prelude::*;
use kirin::parsers::{BoxedParser, DirectlyParsable, HasParser, TokenInput};
use kirin::prelude::Token;

use crate::{ArrayError, DenseArray};

/// A ranked array type with an element type chosen by the language.
/// `None` represents an extent that is only known at runtime.
/// For example, `array<?x4xi64>` has two dimensions, and `array<i64>` has rank zero.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ArrayType<T> {
    element: T,
    shape: Box<[Option<usize>]>,
}

impl<T> ArrayType<T> {
    pub fn new(element: T, shape: impl Into<Box<[Option<usize>]>>) -> Self {
        Self {
            element,
            shape: shape.into(),
        }
    }

    pub fn element(&self) -> &T {
        &self.element
    }

    pub fn shape(&self) -> &[Option<usize>] {
        &self.shape
    }

    pub fn rank(&self) -> usize {
        self.shape.len()
    }

    fn resolve_shape(&self, dynamic_extents: &[usize]) -> Result<Vec<usize>, ArrayError> {
        let mut dynamic = dynamic_extents.iter().copied();
        let shape = self
            .shape
            .iter()
            .map(|extent| extent.or_else(|| dynamic.next()))
            .collect::<Option<Vec<_>>>();
        if let Some(shape) = shape
            && dynamic.next().is_none()
        {
            return Ok(shape);
        }
        Err(ArrayError::DynamicExtentCount {
            expected: self.shape.iter().filter(|extent| extent.is_none()).count(),
            actual: dynamic_extents.len(),
        })
    }
}

impl<T: fmt::Display> fmt::Display for ArrayType<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_ranked(f, "array")
    }
}

impl<T: fmt::Display> ArrayType<T> {
    fn fmt_ranked(&self, f: &mut fmt::Formatter<'_>, name: &str) -> fmt::Result {
        write!(f, "{name}<")?;
        for extent in &self.shape {
            match extent {
                Some(extent) => write!(f, "{extent}x")?,
                None => f.write_str("?x")?,
            }
        }
        write!(f, "{}>", self.element)
    }

    pub(crate) fn array_from_elements<V>(
        &self,
        elements: Vec<V>,
        matches_element: impl Fn(&V, &T) -> bool,
    ) -> Result<DenseArray<V>, ArrayError> {
        let shape = self
            .shape
            .iter()
            .copied()
            .collect::<Option<Vec<_>>>()
            .ok_or(ArrayError::ExpectedStaticShape)?;
        let array = DenseArray::new(shape, elements)?;
        self.validate_elements(array.elements(), matches_element)?;
        Ok(array)
    }

    pub(crate) fn reshape_array<V>(
        &self,
        array: DenseArray<V>,
        dynamic_extents: &[usize],
        matches_element: impl Fn(&V, &T) -> bool,
    ) -> Result<DenseArray<V>, ArrayError> {
        let array = array.reshape(self.resolve_shape(dynamic_extents)?)?;
        self.validate_elements(array.elements(), matches_element)?;
        Ok(array)
    }

    pub(crate) fn validate<V>(
        &self,
        array: &DenseArray<V>,
        matches_element: impl Fn(&V, &T) -> bool,
    ) -> Result<(), ArrayError> {
        self.validate_shape(array.shape())?;
        self.validate_elements(array.elements(), matches_element)
    }

    fn validate_elements<V>(
        &self,
        elements: &[V],
        matches_element: impl Fn(&V, &T) -> bool,
    ) -> Result<(), ArrayError> {
        if let Some(index) = elements
            .iter()
            .position(|value| !matches_element(value, &self.element))
        {
            return Err(ArrayError::ElementType {
                index,
                expected: self.element.to_string(),
            });
        }
        Ok(())
    }

    pub(crate) fn validate_shape(&self, shape: &[usize]) -> Result<(), ArrayError> {
        let expected = self.rank();
        let actual = shape.len();
        if expected != actual {
            return Err(ArrayError::Rank { expected, actual });
        }
        for (axis, (&expected, &actual)) in self.shape.iter().zip(shape).enumerate() {
            if let Some(expected) = expected
                && expected != actual
            {
                return Err(ArrayError::StaticExtent {
                    axis,
                    expected,
                    actual,
                });
            }
        }
        Ok(())
    }
}

impl<T: Clone> DirectlyParsable for ArrayType<T> {}

impl<'t, T: HasParser<'t, Output = T> + Clone + PartialEq + 't> HasParser<'t> for ArrayType<T> {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        Self::ranked_parser("array")
    }
}

impl<'t, T: HasParser<'t, Output = T> + Clone + PartialEq + 't> ArrayType<T> {
    fn ranked_parser<I: TokenInput<'t>>(name: &'static str) -> BoxedParser<'t, I, Self> {
        let extent = just(Token::QuestionMark).to(None).or(select! {
            Token::Int(text) => text,
        }
        .try_map(|text: &str, span| {
            text.parse::<usize>()
                .map(Some)
                .map_err(|_| Rich::custom(span, "expected a non-negative array extent"))
        }));
        just(Token::Identifier(name))
            .ignore_then(
                extent
                    .then_ignore(just(Token::Identifier("x")))
                    .repeated()
                    .collect::<Vec<_>>()
                    .then(T::parser())
                    .delimited_by(just(Token::LAngle), just(Token::RAngle)),
            )
            .map(|(shape, element)| Self::new(element, shape))
            .boxed()
    }
}

/// Project a language's IR type onto the array types it embeds. This is a
/// property of the type system, so value domains and type-level passes share it.
pub trait HasArrayType {
    type Element;

    fn as_array_type(&self) -> Option<&ArrayType<Self::Element>>;
    fn as_array_ref_type(&self) -> Option<&ArrayRefType<Self::Element>>;
}

/// The shape and element contract for a mutable array reference.
/// Dynamic extents may change with each replacement.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ArrayRefType<T>(ArrayType<T>);

impl<T> ArrayRefType<T> {
    pub fn new(contents: ArrayType<T>) -> Self {
        Self(contents)
    }

    pub fn contents(&self) -> &ArrayType<T> {
        &self.0
    }
}

impl<T: fmt::Display> fmt::Display for ArrayRefType<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt_ranked(f, "array_ref")
    }
}

impl<T: Clone> DirectlyParsable for ArrayRefType<T> {}

impl<'t, T: HasParser<'t, Output = T> + Clone + PartialEq + 't> HasParser<'t> for ArrayRefType<T> {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        ArrayType::ranked_parser("array_ref").map(Self::new).boxed()
    }
}
