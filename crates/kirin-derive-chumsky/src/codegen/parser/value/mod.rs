//! Value records use the same formats and field parsers as statements.
//! The record is itself the AST, so there is no IR emission step.
mod checks;
mod generate;

pub(crate) use generate::derive_value;
pub(in crate::codegen) use generate::value_input;
