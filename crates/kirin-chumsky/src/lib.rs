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
//! #[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
//! #[kirin(type = MyType)]
//! pub enum MyDialect {
//!     #[chumsky(format = "$add {lhs}, {rhs} -> {res:type}")]
//!     Add { res: ResultValue, lhs: SSAValue, rhs: SSAValue },
//!     #[chumsky(format = "$scope ({body:ports}) {{ {body:statements} return {body:yields} }}")]
//!     Scope { body: DiGraph },
//! }
//! ```
//!
//! The result prefix in `%sum = add %x, %y -> i64` is automatic. A variadic
//! result must be the final result field. When types are explicit, the
//! number of names must agree with the number of types.
//!
//! Ordered graph bodies use `:statements` and `:yields` together. Each body
//! sees its ports and earlier locals. The format supplies its exit keyword.
//! Use `:body` with ports and captures for a graph with forward references.
//!
//! ## Migrating a custom parser
//!
//! Both parser outputs now require `Clone + PartialEq + Debug`. Replace
//! `HasDialectParser::Output<TypeOutput, LanguageOutput>` with `Output<L>`,
//! where `L: HasParser<'t> + 't` is the enclosing language. The recursive
//! parser returns `L::Output` directly. The generated AST has no `ASTSelf`
//! wrapper or marker field. Type parameters used only by the IR are
//! supplied at emission. The emission trait now takes `HasDialectEmitIR<'t, L>`.
//!
//! For custom statement syntax derive `HasAST`, implement `HasDialectParser`
//! and `PrettyPrint`, then add the statement to its host with `#[wraps]`.
//! Print an ordered body with `print_ordered_block` around
//! `print_ordered_statements`, which lists each statement after the
//! statements it reads and collapses to `{...}` when abbreviated.
//! See `tests/support/graph_statements.rs` for a complete example.

pub mod ast;
mod builtins;
mod function_text;
mod module_text;
mod parsers;
mod traits;

/// Re-export chumsky for downstream use
pub use chumsky;
#[doc(hidden)]
pub use derive_where as __derive_where;
pub use kirin_ir as ir;
pub use kirin_lexer::Token;
#[doc(hidden)]
pub use stacker as __stacker;

pub use ast::*;
pub use function_text::*;
pub use module_text::*;
pub use parsers::*;
pub use traits::*;

// Re-export PrettyPrint trait from kirin_prettyless
#[cfg(feature = "pretty")]
pub use kirin_prettyless::PrettyPrint;

// When derive feature is enabled, also export derive macros with the same names as traits
// This allows `use kirin::parsers::HasParser` to import both trait AND derive
#[cfg(feature = "derive")]
pub use kirin_derive_chumsky::{HasAST, HasParser};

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
        ParseStatementText, ParseStatementTextExt, ParserError, RecursiveParser, RequiredField,
        SimpleParseEmit, TokenInput, parse_ast,
    };
    pub use chumsky::prelude::*;
    pub use kirin_lexer::Token;
    #[cfg(feature = "pretty")]
    pub use kirin_prettyless::prelude::*;

    #[cfg(all(feature = "derive", feature = "pretty"))]
    pub use kirin_derive_chumsky::PrettyPrint;

    #[cfg(feature = "derive")]
    pub use kirin_derive_chumsky::{HasAST, HasParser};
}

#[cfg(test)]
mod tests;
