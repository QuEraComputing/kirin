use kirin_array::{ArrayRefType, ArrayType};

/// A language type whose arrays nest: the element of an array may itself be
/// an array or array reference, as in `array<2xarray<?xi64>>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum RankedType {
    #[default]
    Bottom,
    I64,
    Bool,
    Array(ArrayType<RankedType>),
    ArrayRef(ArrayRefType<RankedType>),
}

impl kirin_ir::Placeholder for RankedType {
    fn placeholder() -> Self {
        Self::Bottom
    }
}

impl std::fmt::Display for RankedType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bottom => f.write_str("bottom"),
            Self::I64 => f.write_str("i64"),
            Self::Bool => f.write_str("bool"),
            Self::Array(array) => array.fmt(f),
            Self::ArrayRef(reference) => reference.fmt(f),
        }
    }
}

impl kirin_prettyless::PrettyPrintViaDisplay for RankedType {}

mod parser_impls {
    use super::RankedType;
    use kirin_array::{ArrayRefType, ArrayType};
    use kirin_chumsky::chumsky::prelude::*;
    use kirin_chumsky::{BoxedParser, DirectlyParsable, HasParser, TokenInput};
    use kirin_lexer::Token;

    impl DirectlyParsable for RankedType {}

    impl<'t> HasParser<'t> for RankedType {
        type Output = RankedType;

        fn parser<I>() -> BoxedParser<'t, I, Self::Output>
        where
            I: TokenInput<'t>,
        {
            recursive(|ty| {
                let scalar = select! {
                    Token::Identifier("bottom") => RankedType::Bottom,
                    Token::Identifier("i64") => RankedType::I64,
                    Token::Identifier("bool") => RankedType::Bool,
                };
                choice((
                    ArrayType::ranked_parser("array", ty.clone()).map(RankedType::Array),
                    ArrayRefType::ranked_parser(ty).map(RankedType::ArrayRef),
                    scalar,
                ))
            })
            .labelled("type")
            .boxed()
        }
    }
}
