//! Code generation for the `HasDialectParser` derive macro.

mod chain;
mod dialect_emit_ir;
mod dispatch;
mod generate;
mod impl_gen;
mod parser_emit_ir;

pub(super) use chain::{ParserChain, ParserPart, token_parser};
