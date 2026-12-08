//! Code generation for type enum derives.
//!
//! When every variant of an enum has a `#[chumsky(format = "...")]` made of
//! literal tokens and `{field}` interpolations, and only plain value fields
//! (no `#[wraps]` or IR fields), the enum is treated as a "type enum" and gets
//! simpler generated code: `Display`, `HasParser`, `DirectlyParsable`, and
//! `PrettyPrintViaDisplay`. `Display` prints exactly the text the parser
//! accepts.

mod display;
mod generate;
mod parser;
mod variant;

#[cfg(test)]
mod tests;

pub use generate::GenerateTypeEnum;
pub use variant::is_type_enum;
