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
//! Ordered graph bodies use `:statements` and `:yields` together, directly
//! inside `{{ .. }}` with a non-empty literal exit between them, as in
//! `{{ {body:statements} return {body:yields} }}`. Each body sees its ports
//! and earlier locals. Use `:body` with ports and captures for a graph with
//! forward references. Every body projection sits directly inside `{{ .. }}`,
//! and a format writes `{{`/`}}` nowhere else.
//!
//! ## Nesting
//!
//! A statement's parser never parses its bodies' statements. It captures
//! each body's braced text as an [`ast::Region`], and [`parse_ast`] parses the
//! regions afterwards with an explicit worklist. Emission and printing walk
//! the nesting with explicit stacks too, so nesting depth costs heap, not
//! stack. A consequence: a statement is chosen from the text before its
//! bodies, so two statements cannot differ only inside a body.
//!
//! Each parse sees its tokens with the bodies nested in them folded to
//! their braces, so parse time is linear in the text however deeply it
//! nests. A handwritten parser that reads braces in place, rather than
//! capturing a body, still works: the driver notices the group it did not
//! capture and parses the source again without folding.
//!
//! ## Migrating a custom parser
//!
//! Parser outputs require `Clone + PartialEq + Debug`. A dialect's
//! `HasDialectParser::Output` is its own AST, without the enclosing
//! language, and `namespaced_parser` takes only the namespace. Capture a
//! body with [`braced_region`] or [`ordered_region`] and build it with
//! `ast::DiGraph::ordered` or the body AST types. `parse_ast` returns
//! [`ast::Parsed`], the root statement with the content of every region;
//! it dereferences to the root. `HasDialectEmitIR` has `open_body`, which
//! emits a body's header, and `emit_output`, which receives the finished
//! bodies. Type parameters used only by the IR are supplied at emission.
//! Parse a standalone definition with `FunctionDefinition::<L>::parse`.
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
mod token_batch;
mod traits;

/// Re-export chumsky for downstream use
pub use chumsky;
#[doc(hidden)]
pub use derive_where as __derive_where;
pub use kirin_ir as ir;
pub use kirin_lexer::Token;

pub use ast::*;
pub use function_text::*;
pub use module_text::*;
pub use parsers::*;
// Used by derived parsers only, so kept out of `parsers` and the prelude.
#[doc(hidden)]
pub use parsers::{
    dispatch::{Route, routed_choice},
    routing::{Admission, StatementHead},
};
pub use token_batch::TokenBatch;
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
        ParseStatementText, ParseStatementTextExt, ParserError, RequiredField, SimpleParseEmit,
        TokenInput, parse_ast,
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
