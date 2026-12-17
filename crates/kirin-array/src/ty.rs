use std::fmt;

use kirin::parsers::chumsky::prelude::*;
use kirin::parsers::{BoxedParser, DirectlyParsable, HasParser, TokenInput};
use kirin::prelude::Token;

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
}

impl<T: fmt::Display> fmt::Display for ArrayType<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_ranked(f, "array")
    }
}

impl<T: fmt::Display> ArrayType<T> {
    /// Print as `name<4x?xelement>`, the form [`ArrayType::ranked_parser`] reads.
    pub fn fmt_ranked(&self, f: &mut fmt::Formatter<'_>, name: &str) -> fmt::Result {
        write!(f, "{name}<")?;
        for extent in &self.shape {
            match extent {
                Some(extent) => write!(f, "{extent}x")?,
                None => f.write_str("?x")?,
            }
        }
        write!(f, "{}>", self.element)
    }
}

impl<T: Clone> DirectlyParsable for ArrayType<T> {}

impl<'t, T: HasParser<'t, Output = T> + Clone + PartialEq + fmt::Debug + 't> HasParser<'t>
    for ArrayType<T>
{
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        Self::ranked_parser("array")
    }
}

impl<'t, T: HasParser<'t, Output = T> + Clone + PartialEq + 't> ArrayType<T> {
    /// Parse a ranked type spelled `name<4x?xelement>`. A language can reuse it
    /// for its own ranked type names, such as `tensor`.
    pub fn ranked_parser<I: TokenInput<'t>>(name: &'static str) -> BoxedParser<'t, I, Self> {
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

impl<'t, T: HasParser<'t, Output = T> + Clone + PartialEq + fmt::Debug + 't> HasParser<'t>
    for ArrayRefType<T>
{
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        ArrayType::ranked_parser("array_ref").map(Self::new).boxed()
    }
}

#[cfg(test)]
mod tests {
    use kirin::parsers::chumsky::prelude::*;
    use kirin::parsers::{BoxedParser, HasParser, TokenInput};
    use kirin::prelude::parse_ast;
    use kirin_test_types::SimpleType;

    use super::{ArrayRefType, ArrayType};

    #[test]
    fn ranked_types_parse_and_print_extents() {
        let array = parse_ast::<ArrayType<SimpleType>>("array<?x4xi64>").unwrap();
        assert_eq!(*array, ArrayType::new(SimpleType::I64, [None, Some(4)]));
        assert_eq!(array.to_string(), "array<?x4xi64>");

        let scalar = parse_ast::<ArrayType<SimpleType>>("array<i64>").unwrap();
        assert_eq!(scalar.rank(), 0);
        assert_eq!(scalar.to_string(), "array<i64>");

        let reference = parse_ast::<ArrayRefType<SimpleType>>("array_ref<2x?xf64>").unwrap();
        assert_eq!(
            *reference,
            ArrayRefType::new(ArrayType::new(SimpleType::F64, [Some(2), None]))
        );
        assert_eq!(reference.to_string(), "array_ref<2x?xf64>");
    }

    /// A shaped type outside this crate reuses the ranked parser and printer
    /// under its own name, next to the crate's own `array`.
    #[derive(Debug, Clone, PartialEq)]
    enum Shaped {
        Array(ArrayType<SimpleType>),
        Tensor(ArrayType<SimpleType>),
    }

    impl std::fmt::Display for Shaped {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::Array(array) => array.fmt(f),
                Self::Tensor(tensor) => tensor.fmt_ranked(f, "tensor"),
            }
        }
    }

    impl<'t> HasParser<'t> for Shaped {
        type Output = Self;

        fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
            choice((
                ArrayType::ranked_parser("array").map(Shaped::Array),
                ArrayType::ranked_parser("tensor").map(Shaped::Tensor),
            ))
            .boxed()
        }
    }

    #[test]
    fn other_ranked_names_reuse_the_parser_and_printer() {
        let Shaped::Tensor(ty) = parse_ast::<Shaped>("tensor<4x?xf32>").unwrap().into_root() else {
            panic!("expected a tensor type");
        };
        assert_eq!(ty, ArrayType::new(SimpleType::F32, [Some(4), None]));
        for source in ["tensor<4x?xf32>", "array<4x?xf32>", "tensor<i64>"] {
            let ty = parse_ast::<Shaped>(source).unwrap().into_root();
            assert_eq!(ty.to_string(), source);
        }
    }

    #[test]
    fn malformed_dimensions_are_rejected() {
        for source in [
            "array<-1x4xi64>",
            "array<4i64>",
            "array<4x>",
            "array<4x?>",
            "array<>",
            "array<4x4xi64",
            "array_ref<4xi64>",
        ] {
            assert!(
                parse_ast::<ArrayType<SimpleType>>(source).is_err(),
                "{source} should not parse as an array type",
            );
        }
        for source in ["array_ref<-1xi64>", "array_ref<4x>", "array<4xi64>"] {
            assert!(
                parse_ast::<ArrayRefType<SimpleType>>(source).is_err(),
                "{source} should not parse as an array reference type",
            );
        }
    }
}
