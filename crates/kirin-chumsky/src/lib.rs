// Parser combinators produce deeply nested types; internal functions thread many parameters.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

//! # kirin-chumsky
//!
//! Runtime API for Kirin chumsky parsers, providing traits and common syntax nodes
//! for parsing dialect definitions.
//!
//! # Quick Start
//!
//! Two primary parsing APIs:
//!
//! - **Statement-level** — [`ParseStatementText::parse_statement`] on `StageInfo<L>`:
//!
//!   ```ignore
//!   use kirin_chumsky::prelude::*;
//!
//!   let mut stage: StageInfo<MyLang> = StageInfo::default();
//!   let stmt = stage.parse_statement("%res = add %a, %b")?;
//!   ```
//!
//! - **File-level** — [`ParseProgramText::parse`] on `Program<StageInfo<L>>`:
//!
//!   ```ignore
//!   use kirin_chumsky::prelude::*;
//!
//!   let mut program: Program<StageInfo<MyLang>> = Program::new();
//!   let functions = program.parse(src)?;
//!   ```
//!
//! For lower-level control, [`parse_ast`] still parses text into an AST without
//! emitting IR, and [`EmitContext`] gives full control over SSA name
//! registration.
//!
//! [`ParseModuleText::parse_module`] parses a standalone
//! `mod @name { statement; ... }` into a stage, located the same way as
//! for [`ParseStatementText`].
//! Each member has its own SSA scope and uses the dialect statement parser.
//! In whole-program text the module is written `stage @A mod @name { ... }`.
//!
//! # Defining Dialects
//!
//! ```ignore
//! use kirin::parsers::{HasParser, PrettyPrint};
//! use kirin::ir::Dialect;
//!
//! #[derive(Dialect, HasParser, PrettyPrint)]
//! #[kirin(type = MyType)]
//! pub enum MyDialect {
//!     #[chumsky(format = "{res:name} = add {lhs}, {rhs}")]
//!     Add { res: ResultValue, lhs: SSAValue, rhs: SSAValue },
//! }
//! ```

pub mod ast;
mod builtins;
mod function_text;
mod module_text;
mod parsers;
mod token_batch;
mod traits;

/// Re-export chumsky for downstream use
pub use chumsky;
pub use kirin_ir as ir;
pub use kirin_lexer::Token;

pub use ast::*;
pub use function_text::*;
pub use module_text::*;
pub use parsers::*;
pub use token_batch::TokenBatch;
pub use traits::*;

// Re-export PrettyPrint trait from kirin_prettyless
#[cfg(feature = "pretty")]
pub use kirin_prettyless::PrettyPrint;

// When derive feature is enabled, also export derive macros with the same names as traits
// This allows `use kirin::parsers::HasParser` to import both trait AND derive
#[cfg(feature = "derive")]
pub use kirin_derive_chumsky::HasParser;

#[cfg(all(feature = "derive", feature = "pretty"))]
pub use kirin_derive_chumsky::PrettyPrint;

/// Prelude module for convenient imports
pub mod prelude {
    pub use crate::ast;
    pub use crate::function_text::{
        FunctionParseError, FunctionParseErrorKind, ParseDispatch, ParseProgramText,
    };
    pub use crate::module_text::{ParseModuleText, ParseModuleTextExt};
    pub use crate::parsers::*;
    pub use crate::traits::{
        BoxedParser, ChumskyError, DirectlyParsable, EmitContext, EmitError, EmitIR, FieldParser,
        HasDialectParser, HasParser, OptionalField, ParseEmit, ParseError, ParseField,
        ParseStatementText, ParseStatementTextExt, ParserError, RecursiveParser, SimpleParseEmit,
        TokenInput, parse_ast,
    };
    pub use chumsky::prelude::*;
    pub use kirin_lexer::Token;
    #[cfg(feature = "pretty")]
    pub use kirin_prettyless::prelude::*;

    #[cfg(all(feature = "derive", feature = "pretty"))]
    pub use kirin_derive_chumsky::PrettyPrint;

    #[cfg(feature = "derive")]
    pub use kirin_derive_chumsky::HasParser;
}

#[cfg(test)]
mod tests;
