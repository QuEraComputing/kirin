//! Core traits for Kirin chumsky parsers

mod emit_collections;
mod emit_ir;
mod emit_parsed;
mod emit_scope;
mod has_dialect_emit_ir;
mod has_parser;
mod has_parser_emit_ir;
mod parse_emit;
mod parse_field;
mod parse_text;
mod source;
mod strict_list;

use chumsky::prelude::*;
use kirin_lexer::Token;

/// Standard error type for Kirin chumsky parsers.
pub type ParserError<'t> = extra::Err<Rich<'t, Token<'t>, SimpleSpan>>;

/// Type alias for a boxed parser.
pub type BoxedParser<'t, I, O> = Boxed<'t, 't, I, O, ParserError<'t>>;

pub use emit_ir::*;
pub use emit_parsed::{Bodies, Body, OpenBody};
pub use has_dialect_emit_ir::*;
pub use has_parser::*;
pub use has_parser_emit_ir::*;
pub use parse_emit::{ChumskyError, ParseEmit, SimpleParseEmit};
pub use parse_field::{EmitDefaultField, FieldParser, OptionalField, ParseField, RequiredField};
pub use parse_text::*;
pub(crate) use source::SourceTokens;
pub use strict_list::StrictList;
