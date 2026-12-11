//! Code generation for type enum derives.
//!
//! An enum without `#[kirin(type = ...)]` whose variants have only plain value
//! fields (no `#[wraps]` or IR fields) and a `#[chumsky(format = "...")]` made
//! of literal tokens, `{field}` interpolations, and at most one trailing
//! `[...]` optional section (RFC 0005) is treated as a "type enum" and gets
//! simpler generated code: `Display`, `HasParser`, `DirectlyParsable`, and
//! `PrettyPrintViaDisplay`. A variant with exactly one unnamed field may omit
//! its format, which defaults to `{0}`. `Display` prints each variant's format
//! with its fields' own `Display` (and `?` / omitted suffixes for trailing
//! optionals), so a value round-trips only if its fields print text their
//! parsers accept.

mod display;
mod generate;
mod parser;
mod variant;

#[cfg(test)]
mod tests;

pub use generate::GenerateTypeEnum;
pub use variant::is_type_enum;
