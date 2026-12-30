//! Code generation for chumsky derive macros.

mod ast;
mod bounds;
mod config;
mod emit_ir;
mod helpers;
mod parser;
mod pretty_print;
mod substitutions;
pub(crate) mod type_enum;
pub(crate) mod value_recursion;

pub(crate) use bounds::{ImplBounds, init_where_clause};
pub(crate) use config::{StatementSyntax, Statements, Syntax};
pub(crate) use helpers::{
    AstShape, MatchTarget, collect_wrapper_types, filter_ast_fields, format_for_statement,
    generate_enum_match,
};
pub(crate) use parser::derive_value;
pub(crate) use pretty_print::derive_value_print;

pub use self::pretty_print::GeneratePrettyPrint;
