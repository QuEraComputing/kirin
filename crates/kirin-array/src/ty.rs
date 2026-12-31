use std::fmt;

use kirin::parsers::chumsky::prelude::*;
use kirin::parsers::{BoxedParser, DirectlyParsable, HasParser, ParserError, TokenInput};
use kirin::prelude::{PrettyPrintViaDisplay, Token};

/// A ranked array type with an element type chosen by the language.
/// `None` represents an extent that is only known at runtime.
/// For example, `array<?x4xi64>` has two dimensions, and `array<i64>` has rank zero.
///
/// The element is boxed, so a language type can contain arrays of itself:
/// `enum Ty { I64, Array(ArrayType<Ty>) }`. Such a type can derive its parser
/// and printer with `#[chumsky(value)]`. A handwritten parser reads its arrays
/// with [`ArrayType::ranked_parser`] inside its own recursive parser.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ArrayType<T> {
    element: Box<T>,
    shape: Box<[Option<usize>]>,
}

impl<T> ArrayType<T> {
    pub fn new(element: T, shape: impl Into<Box<[Option<usize>]>>) -> Self {
        Self {
            element: Box::new(element),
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

    /// Parse `name<dims x element>`, such as `tensor<4x?xf32>` for
    /// `name = "tensor"`, reading the element with `element`. Other shaped
    /// types reuse this parser by mapping its result into their own type, and a
    /// recursive language type passes its own recursive parser as `element`.
    pub fn ranked_parser<'t, I, P>(name: &'static str, element: P) -> BoxedParser<'t, I, Self>
    where
        I: TokenInput<'t>,
        P: Parser<'t, I, T, ParserError<'t>> + Clone + 't,
        T: 't,
    {
        let extent = just(Token::QuestionMark).to(None).or(select! {
            Token::Int(text) => text,
        }
        .try_map(|text: &str, span| {
            text.parse::<usize>()
                .map(Some)
                .map_err(|_| Rich::custom(span, "expected a non-negative extent"))
        }));
        just(Token::Identifier(name))
            .ignore_then(
                extent
                    .then_ignore(just(Token::Identifier("x")))
                    .repeated()
                    .collect::<Vec<_>>()
                    .then(element)
                    .delimited_by(just(Token::LAngle), just(Token::RAngle)),
            )
            .map(|(shape, element)| Self::new(element, shape))
            .boxed()
    }

    /// Print as `name<dims x element>`, the inverse of
    /// [`ArrayType::ranked_parser`] with the same `name`. A shaped type that
    /// reuses the parser under its own name prints through this, so
    /// `display_as("tensor")` writes `tensor<4x?xf32>` and not `array<..>`.
    pub fn display_as<'a>(&'a self, name: &'a str) -> impl fmt::Display + 'a
    where
        T: fmt::Display,
    {
        fmt::from_fn(move |f| self.fmt_ranked(f, name))
    }

    fn fmt_ranked(&self, f: &mut fmt::Formatter<'_>, name: &str) -> fmt::Result
    where
        T: fmt::Display,
    {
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

impl<T: fmt::Display> fmt::Display for ArrayType<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_ranked(f, "array")
    }
}

impl<T: fmt::Display> PrettyPrintViaDisplay for ArrayType<T> {}

impl<T: Clone> DirectlyParsable for ArrayType<T> {}

impl<'t, T: HasParser<'t, Output = T> + Clone + PartialEq + fmt::Debug + 't> HasParser<'t>
    for ArrayType<T>
{
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        Self::ranked_parser("array", T::parser())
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

    /// Parse `array_ref<dims x element>`, reading the element with `element`.
    pub fn ranked_parser<'t, I, P>(element: P) -> BoxedParser<'t, I, Self>
    where
        I: TokenInput<'t>,
        P: Parser<'t, I, T, ParserError<'t>> + Clone + 't,
        T: 't,
    {
        ArrayType::ranked_parser("array_ref", element)
            .map(Self::new)
            .boxed()
    }
}

impl<T: fmt::Display> fmt::Display for ArrayRefType<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt_ranked(f, "array_ref")
    }
}

impl<T: fmt::Display> PrettyPrintViaDisplay for ArrayRefType<T> {}

impl<T: Clone> DirectlyParsable for ArrayRefType<T> {}

impl<'t, T: HasParser<'t, Output = T> + Clone + PartialEq + fmt::Debug + 't> HasParser<'t>
    for ArrayRefType<T>
{
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        Self::ranked_parser(T::parser())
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

    #[test]
    fn a_type_may_derive_arrays_of_itself() {
        use kirin::prelude::{HasParser, PrettyPrint};

        #[derive(Debug, Clone, PartialEq, HasParser, PrettyPrint)]
        #[chumsky(value)]
        enum Ty {
            #[chumsky(format = "i64")]
            I64,
            #[chumsky(format = "{0}")]
            Array(ArrayType<Ty>),
        }

        let nested = parse_ast::<Ty>("array<3xarray<?xi64>>")
            .unwrap()
            .into_root();
        let inner = Ty::Array(ArrayType::new(Ty::I64, [None]));
        assert_eq!(nested, Ty::Array(ArrayType::new(inner, [Some(3)])));
        assert_eq!(nested.to_string(), "array<3xarray<?xi64>>");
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
                Self::Tensor(tensor) => tensor.display_as("tensor").fmt(f),
            }
        }
    }

    impl<'t> HasParser<'t> for Shaped {
        type Output = Self;

        fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
            choice((
                ArrayType::ranked_parser("array", SimpleType::parser()).map(Shaped::Array),
                ArrayType::ranked_parser("tensor", SimpleType::parser()).map(Shaped::Tensor),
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
