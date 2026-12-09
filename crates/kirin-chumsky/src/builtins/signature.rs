use std::marker::PhantomData;

use chumsky::prelude::*;
use kirin_ir::Signature;
use kirin_lexer::Token;

use crate::traits::{BoxedParser, DirectlyParsable, HasParser, ParserError, TokenInput};

impl<T> DirectlyParsable for Signature<T> where T: DirectlyParsable + Clone + PartialEq + 'static {}

/// `(T, ..)` followed by the result types as [`SignatureResults`] parses them.
impl<'t, T> HasParser<'t> for Signature<T>
where
    T: HasParser<'t, Output = T> + Clone + PartialEq + 'static,
{
    type Output = Signature<T>;

    fn parser<I>() -> BoxedParser<'t, I, Self::Output>
    where
        I: TokenInput<'t>,
    {
        T::parser()
            .separated_by(just(Token::Comma))
            .collect::<Vec<_>>()
            .delimited_by(just(Token::LParen), just(Token::RParen))
            .then(SignatureResults::<T>::parser())
            .map(|(params, results)| Signature::new(params, results, ()))
            .labelled("signature")
            .boxed()
    }
}

/// The result types of a signature, as written after its parameters: nothing
/// for no results, `-> T` for one, and `-> (T, T, ..)` for two or more.
///
/// A single type is tried before a list, so any type whose text starts with
/// `(` takes precedence: `-> ()` is one result in a language whose type is
/// written `()`, and an error in any other. No result is written as no arrow,
/// so no result list is ever written `()`. A type written as a parenthesized
/// list, such as a tuple `(A, B)`, would read `-> (A, B)` as one result, so
/// two results would not read back; no type in this workspace is written
/// that way. [`Signature::display_results`] prints the same forms.
pub struct SignatureResults<T>(PhantomData<T>);

impl<T> SignatureResults<T> {
    /// Unlike a [`HasParser`] parser, the result is not boxed, so `T`'s parsed
    /// values need not outlive the input text.
    pub fn parser<'t, I>() -> impl Parser<'t, I, Vec<T::Output>, ParserError<'t>> + Clone
    where
        T: HasParser<'t>,
        I: TokenInput<'t>,
    {
        let one = T::parser().map(|result| vec![result]);
        let several = T::parser()
            .separated_by(just(Token::Comma))
            .at_least(2)
            .collect::<Vec<_>>()
            .delimited_by(just(Token::LParen), just(Token::RParen));
        just(Token::Arrow)
            .ignore_then(one.or(several))
            .or_not()
            .map(Option::unwrap_or_default)
            .labelled("result types")
    }
}
