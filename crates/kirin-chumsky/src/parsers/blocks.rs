use crate::ast::*;
use crate::traits::*;
use chumsky::prelude::*;
use kirin_lexer::Token;

use super::values::ssa_name;

/// Parses a block label.
///
/// Matches: `^bb0`
pub fn block_label<'t, I>() -> impl Parser<'t, I, BlockLabel<'t>, ParserError<'t>>
where
    I: TokenInput<'t>,
{
    select! { Token::Block(name) = e => Spanned {
        value: name,
        span: e.span(),
    }}
    .map(|name| BlockLabel { name })
    .labelled("block label")
}

/// Parses a block argument.
///
/// Matches: `%arg: type`
///
/// The type parameter `T` specifies the type annotation type (typically the TypeLattice).
/// The parser produces `BlockArgument<'t, <T as HasParser>::Output>`.
pub fn block_argument<'t, I, T>()
-> impl Parser<'t, I, Spanned<BlockArgument<'t, <T as HasParser<'t>>::Output>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    ssa_name()
        .then_ignore(just(Token::Colon))
        .then(T::parser().map_with(|ty, e| Spanned {
            value: ty,
            span: e.span(),
        }))
        .map_with(|(name, ty), e| Spanned {
            value: BlockArgument { name, ty },
            span: e.span(),
        })
        .labelled("block argument")
}

/// Parses a list of block arguments.
///
/// Matches: `(%arg0: i32, %arg1: f64)` or `()` for empty argument lists.
///
/// The type parameter `T` specifies the type annotation type (typically the TypeLattice).
/// The parser produces `Vec<Spanned<BlockArgument<'t, <T as HasParser>::Output>>>`.
pub fn block_argument_list<'t, I, T>()
-> impl Parser<'t, I, Vec<Spanned<BlockArgument<'t, <T as HasParser<'t>>::Output>>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    block_argument::<_, T>()
        .separated_by(just(Token::Comma))
        .allow_trailing()
        .collect::<Vec<_>>()
        .delimited_by(just(Token::LParen), just(Token::RParen))
        .labelled("block arguments")
}

/// Parses a bare list of block arguments (no surrounding parentheses).
///
/// Matches: `%arg0: i32, %arg1: f64` or empty
///
/// Use this for `:args` body projections where the caller provides delimiter tokens
/// via the format string.
pub fn block_argument_list_bare<'t, I, T>()
-> impl Parser<'t, I, Vec<Spanned<BlockArgument<'t, <T as HasParser<'t>>::Output>>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    block_argument::<_, T>()
        .separated_by(just(Token::Comma))
        .allow_trailing()
        .collect::<Vec<_>>()
        .labelled("block arguments (bare)")
}

/// Parses a block header.
///
/// Matches:
/// - `^bb0(%arg0: i32, %arg1: f64)`
/// - `^bb0()` for explicit empty argument lists
/// - `^bb0` for omitted empty argument lists
///
/// The type parameter `T` specifies the type annotation type (typically the TypeLattice).
/// The parser produces `BlockHeader<'t, <T as HasParser>::Output>`.
pub fn block_header<'t, I, T>()
-> impl Parser<'t, I, Spanned<BlockHeader<'t, <T as HasParser<'t>>::Output>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    let arguments = block_argument_list::<_, T>()
        .or_not()
        .map(|args| args.unwrap_or_default());

    block_label()
        .then(arguments)
        .map_with(|(label, arguments), e| Spanned {
            value: BlockHeader { label, arguments },
            span: e.span(),
        })
        .labelled("block header")
}

fn untagged_block<'t, I, T>()
-> impl Parser<'t, I, Spanned<Block<'t, <T as HasParser<'t>>::Output>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    block_header::<_, T>()
        .then(super::braced_region(RegionKind::Block))
        .map_with(|(header, body), e| {
            let h = header.value;
            Spanned {
                value: Block {
                    label: Some(h.label.name),
                    arguments: h.arguments,
                    body,
                },
                span: e.span(),
            }
        })
}

/// Parses a standalone block: `block ^bb0(%x: i32) { ... }`.
pub fn block<'t, I, T>()
-> impl Parser<'t, I, Spanned<Block<'t, <T as HasParser<'t>>::Output>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    just(Token::Identifier("block"))
        .ignore_then(untagged_block::<_, T>())
        .labelled("block")
}

/// Parses a CFG: `cfg { ^entry() { ... } ^exit() { ... } }`.
pub fn cfg<'t, I, T>() -> impl Parser<'t, I, CFG<'t, <T as HasParser<'t>>::Output>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    just(Token::Identifier("cfg"))
        .ignore_then(callable_cfg::<_, T>())
        .labelled("cfg")
}

/// Parses a callable's braced CFG without the `cfg` discriminator.
pub fn callable_cfg<'t, I, T>()
-> impl Parser<'t, I, CFG<'t, <T as HasParser<'t>>::Output>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    cfg_body::<_, T>()
        .delimited_by(just(Token::LBrace), just(Token::RBrace))
        .map(|blocks| CFG { blocks })
}

/// Parses the blocks of a CFG without delimiters, for `{body:body}`.
pub fn cfg_body<'t, I, T>()
-> impl Parser<'t, I, Vec<Spanned<Block<'t, <T as HasParser<'t>>::Output>>>, ParserError<'t>>
where
    I: TokenInput<'t>,
    T: HasParser<'t>,
{
    untagged_block::<_, T>()
        .then_ignore(just(Token::Semicolon).or_not())
        .repeated()
        .collect::<Vec<_>>()
        .labelled("cfg body")
}
