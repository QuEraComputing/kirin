//! Derived metadata: derive, install, verify — never repair.
//!
//! A *mirror* is metadata that is fully recoverable from authoritative IR.
//! This is implemented in [`StageInfo`](crate::StageInfo) where the mirrors are
//! stored in the [`StageInfo::ssas`](crate::StageInfo::ssas) arenas, and the
//! authoritative IR is stored in the [`StageInfo::nodes`](crate::StageInfo::nodes)
//! arenas.
//!
//! Currently, there are five mirrors:
//!  1. [`SSAInfo::uses`](crate::SSAInfo) collects each SSA-value's uses. These
//!     mirror an SSA-value's uses in the IR's statement operand slots and `DiGraph` yield slots;
//!  2. [`BlockInfo::predecessors`](crate::BlockInfo) collects a block's predecessors.
//!     These mirror the successor references carried by terminators in the IR;
//!  3. [`BlockInfo::statements`](crate::BlockInfo) and
//!     [`BlockInfo::terminator`](crate::BlockInfo) summarize a block's body. These
//!     mirror the `prev`/`next` links on the block's member statements, partitioned
//!     into the non-terminator chain and the terminator that sits outside it;
//!  4. [`CFGInfo::blocks`](crate::node::CFGInfo) summarizes a CFG's block list. This mirrors the
//!     `prev`/`next` links on the blocks parented to that CFG;
//!  5. The member map and optional petgraph of every [`DiGraphInfo`](crate::DiGraphInfo) and
//!     [`UnGraphInfo`](crate::UnGraphInfo). These mirror the statements parented to the
//!     graph and the value-derived connectivity between them (see
//!     [`graph_topology`](self::mirrors::graph_topology)).
//!
//! Mirrors 3 and 4 are reconstructed by the shared chain walker [`derive_chains`](self::chain::derive_chains)
//!  in [`chain`](self::chain), which never reads the summary it is deriving.
//!
//! The authoritative slots in the IR are the ground truth; a mirror is a
//! cache over them that exists to answer the reverse question cheaply.
//!
//! All derived services follow a split:
//!
//! - [`derive_mirrors`] is **pure**: it reads a stage and computes what the
//!   mirrors *should* be, reporting [`Finding`]s when the authoritative IR is
//!   itself broken.
//! - [`install_mirrors`] writes them, and is used **only** at finalization,
//!   before a stage is published.
//! - [`verify_derived`] is **read-only**: it derives a fresh copy, compares it
//!   with what is installed, and throws the copy away.
//!
//! Derivation also checks the links no mirror is derived from: every SSA
//! value's kind must name a live owner, and every body's parent statement
//! must be live (see [`owners`](self::owners)).
//!
//! The two error types name the two different diagnoses:
//!
//! - [`DeriveError`] — the authoritative IR is corrupt (an operand names a
//!   tombstoned value, a terminator targets a deleted block).
//! - [`VerifyError::Mismatch`] — the authoritative IR is fine, but installed
//!   metadata disagrees with it, so the **mutation layer** is at fault.

mod chain;
mod compare;
mod derive;
mod error;
#[cfg(test)]
mod graph_tests;
mod mirrors;
mod owners;
mod since;
#[cfg(test)]
mod since_tests;
mod slot_map;
#[cfg(test)]
mod tests;

pub use chain::{ChainDefect, ChainFinding};
pub use derive::verify_derived;
pub use error::{DanglingParent, DeriveError, Finding, Mismatch, VerifyError};
pub use mirrors::block_body::BlockBody;

pub(crate) use derive::{derive_mirrors, derive_partial, install_mirrors};
pub(crate) use since::Since;
use slot_map::SlotMap;
