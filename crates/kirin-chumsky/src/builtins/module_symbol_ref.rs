use crate::{BoxedParser, DirectlyParsable, HasParser, TokenInput, symbol};
use chumsky::prelude::*;
use kirin_ir::ModuleSymbolRef;
use kirin_lexer::Token;

impl DirectlyParsable for ModuleSymbolRef {}

impl<'t> HasParser<'t> for ModuleSymbolRef {
    type Output = Self;

    fn parser<I: TokenInput<'t>>() -> BoxedParser<'t, I, Self> {
        symbol()
            .then(just(Token::DoubleColon).ignore_then(symbol()).or_not())
            .map(|(first, second)| match second {
                Some(member) => Self::qualified(first.name, member.name),
                None => Self::local(first.name),
            })
            .boxed()
    }
}
