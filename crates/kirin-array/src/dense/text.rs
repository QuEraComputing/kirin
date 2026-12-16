use std::fmt;

use kirin::parsers::chumsky::prelude::*;
use kirin::parsers::{BoxedParser, DirectlyParsable, HasParser, TokenInput};
use kirin::prelude::{ArenaDoc, Dialect, DocAllocator, Document, PrettyPrint, Token};

use super::DenseArray;

impl<V: fmt::Display> fmt::Display for DenseArray<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn list(f: &mut fmt::Formatter<'_>, items: &[impl fmt::Display]) -> fmt::Result {
            f.write_str("[")?;
            for (index, item) in items.iter().enumerate() {
                if index != 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{item}")?;
            }
            f.write_str("]")
        }

        f.write_str("dense<")?;
        list(f, self.shape())?;
        f.write_str(", ")?;
        list(f, self.elements())?;
        f.write_str(">")
    }
}

impl<V: PrettyPrint> PrettyPrint for DenseArray<V> {
    fn namespaced_pretty_print<'a, L: Dialect + PrettyPrint>(
        &self,
        doc: &'a Document<'a, L>,
        namespace: &[&str],
    ) -> ArenaDoc<'a>
    where
        L::Type: fmt::Display,
    {
        let shape = doc.list(self.shape().iter(), ", ", |extent| extent.pretty_print(doc));
        let elements = doc.list(self.elements().iter(), ", ", |element| {
            element.namespaced_pretty_print(doc, namespace)
        });
        doc.text("dense<[") + shape + doc.text("], [") + elements + doc.text("]>")
    }
}

impl<V: Clone> DirectlyParsable for DenseArray<V> {}

impl<'t, V: HasParser<'t, Output = V> + Clone + PartialEq + std::fmt::Debug + 't> HasParser<'t>
    for DenseArray<V>
{
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        let shape = usize::parser()
            .separated_by(just(Token::Comma))
            .collect::<Vec<_>>()
            .delimited_by(just(Token::LBracket), just(Token::RBracket));
        let elements = V::parser()
            .separated_by(just(Token::Comma))
            .collect::<Vec<_>>()
            .delimited_by(just(Token::LBracket), just(Token::RBracket));
        just(Token::Identifier("dense"))
            .ignore_then(
                shape
                    .then_ignore(just(Token::Comma))
                    .then(elements)
                    .delimited_by(just(Token::LAngle), just(Token::RAngle)),
            )
            .try_map(|(shape, elements), span| {
                Self::new(shape, elements).map_err(|error| Rich::custom(span, error.to_string()))
            })
            .boxed()
    }
}
