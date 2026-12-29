//! Code generation for the `HasDialectParser` derive macro.

mod chain;
mod dialect_emit_ir;
mod dispatch;
mod generate;
mod impl_gen;
mod parser_emit_ir;
mod value;

pub(crate) use value::derive_value;
pub(in crate::codegen) use value::value_input;
