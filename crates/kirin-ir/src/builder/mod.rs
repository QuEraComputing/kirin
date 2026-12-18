//! IR construction via [`BuilderStageInfo`].
//!
//! The builder module provides the mutable construction API for IR nodes.
//! All construction goes through [`BuilderStageInfo`], which holds build-time
//! arenas with placeholder support ([`BuilderSSAInfo`](crate::BuilderSSAInfo),
//! [`BuilderSSAKind`](crate::BuilderSSAKind)).
//!
//! # Workflow
//!
//! ```text
//! BuilderStageInfo::default()
//!   → stage.statement()          create statements
//!   → stage.block_argument()     create placeholder SSAs
//!   → stage.statement_result()   create a result before its statement
//!   → stage.block()              build blocks (resolves placeholders)
//!   → stage.cfg()             group blocks into cfgs
//!   → stage.staged_function()    register callable functions
//!   → stage.specialize()         add specializations
//!   → stage.finalize()           validate → StageInfo (clean SSAInfo)
//! ```
//!
//! See [`BuilderStageInfo`] for detailed usage examples.
//!
//! [`StageInfo::with_builder`](crate::StageInfo::with_builder) lends its
//! closure a [`Builder`], a handle to a builder that has the same methods but
//! never gives out the `BuilderStageInfo` it borrows, so the session's own
//! builder cannot be taken, assigned over or swapped, and the session can
//! always be undone. An owned `BuilderStageInfo` lends one with
//! [`builder`](BuilderStageInfo::builder), and both implement
//! [`AsBuildStage`] for code that takes either.

mod block;
mod cfg;
mod context;
pub mod digraph;
pub mod error;
mod graph_common;
mod handle;
mod handle_methods;
mod module;
mod redefine;
mod results;
pub(crate) mod session;
mod specialization;
mod ssas;
mod stage_fields;
mod stage_info;
mod staged;
pub mod ungraph;

pub use handle::{AsBuildStage, Builder};
pub use session::Savepoint;
pub use ssas::{SSAMut, SSARef};
pub use stage_fields::SymbolTableMut;
pub use stage_info::{BuilderStageInfo, FinalizeError};

use std::collections::HashMap;

use crate::InternTable;
use crate::node::ssa::BuilderKey;
use crate::node::symbol::Symbol;

/// Resolve a `BuilderKey` to a positional index.
///
/// Panics if the key is out of bounds or the name is not found.
fn resolve_builder_key(
    key: BuilderKey,
    len: usize,
    name_to_index: &HashMap<Symbol, usize>,
    symbols: &InternTable<String, Symbol>,
    context: &str,
) -> usize {
    match key {
        BuilderKey::Index(i) => {
            assert!(
                i < len,
                "{context} index {i} out of bounds (declared {len})"
            );
            i
        }
        BuilderKey::Named(sym) => {
            if let Some(&i) = name_to_index.get(&sym) {
                i
            } else {
                let name = symbols
                    .resolve(sym)
                    .cloned()
                    .unwrap_or_else(|| format!("<symbol:{}>", usize::from(sym)));
                panic!("{context} named \"{name}\" not found in builder declarations");
            }
        }
    }
}
