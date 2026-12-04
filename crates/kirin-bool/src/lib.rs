//! The boolean type `bool` and its literals `true` and `false`.
//!
//! [`BoolType`] is the type, written `bool`. A Rust `bool` is its
//! compile-time value: it already parses and prints as `true`/`false`, and
//! `Typeof<BoolType>` gives it its type, so a boolean constant is
//! `Constant<bool, BoolType>`:
//!
//! ```text
//! %flag = constant true -> bool;
//! ```
//!
//! A language whose type enum has a boolean variant can implement
//! `Typeof<YourType> for bool` itself.

use std::fmt::{Display, Formatter};

use kirin::ir::{Placeholder, Typeof};
use kirin::parsers::chumsky::prelude::*;
use kirin::parsers::{BoxedParser, DirectlyParsable, HasParser, Token, TokenInput};
use kirin::pretty::PrettyPrintViaDisplay;

#[cfg(test)]
mod tests;

/// The boolean type, written `bool`. Its values are `true` and `false`.
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BoolType;

impl Display for BoolType {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str("bool")
    }
}

impl PrettyPrintViaDisplay for BoolType {}
impl DirectlyParsable for BoolType {}

impl<'t> HasParser<'t> for BoolType {
    type Output = BoolType;

    fn parser<I>() -> BoxedParser<'t, I, Self::Output>
    where
        I: TokenInput<'t>,
    {
        just(Token::Identifier("bool"))
            .to(BoolType)
            .labelled("bool type")
            .boxed()
    }
}

impl Placeholder for BoolType {
    fn placeholder() -> Self {
        BoolType
    }
}

impl Typeof<BoolType> for bool {
    fn type_of(&self) -> BoolType {
        BoolType
    }
}
