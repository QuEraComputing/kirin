//! Pretty printing support for Kirin IR.
//!
//! This crate provides a pretty printing framework for Kirin IR, built on top
//! of the `prettyless` library. It offers:
//!
//! - [`Config`] - Configuration options for formatting output
//! - [`Document`] - A document builder for constructing pretty-printed output
//! - [`PrettyPrint`] - Core trait for defining how types render to documents
//! - [`PrettyPrintExt`] - Extension trait with convenience methods
//!
//! # Example
//!
//! ```ignore
//! use kirin_prettyless::{Config, PrettyPrintExt};
//!
//! // Render an IR node to string with default config
//! let output = statement.sprint(&context);
//!
//! // Render with custom config via builder
//! let output = statement.render(&context)
//!     .config(Config::default().with_width(80))
//!     .into_string();
//! ```

mod config;
mod document;
mod error;
mod impls;
mod print_field;
mod program;
mod traits;

// Re-export main types
pub use config::Config;
pub use document::Document;
pub use print_field::{OptionalPrintField, PrintField};
pub use program::{
    FunctionRenderBuilder, PrintExt, ProgramDocument, ProgramPrintExt, ProgramRenderBuilder,
    RenderDispatch,
};

pub use error::RenderError;
#[cfg(feature = "derive")]
pub use kirin_derive_prettyless::RenderDispatch;
pub use traits::{PrettyPrint, PrettyPrintExt, PrettyPrintViaDisplay, RenderBuilder};

// Re-export from prettyless for convenience
pub use prettyless::{Arena, DocAllocator};
pub type ArenaDoc<'a> = prettyless::DocBuilder<'a, Arena<'a>>;

/// Literal formatting used by generated value printers.
#[doc(hidden)]
pub mod value_literals {
    pub use crate::impls::format_f64;
    pub use kirin_lexer::escape_string_literal;
}

/// Prelude module for common imports.
pub mod prelude {
    pub use crate::{
        ArenaDoc, Config, DocAllocator, Document, FunctionRenderBuilder, OptionalPrintField,
        PrettyPrint, PrettyPrintExt, PrettyPrintViaDisplay, PrintExt, PrintField, ProgramDocument,
        ProgramPrintExt, ProgramRenderBuilder, RenderDispatch, RenderError,
    };
    pub use prettyless;
}

#[cfg(feature = "bat")]
mod bat;

#[cfg(test)]
mod tests;
