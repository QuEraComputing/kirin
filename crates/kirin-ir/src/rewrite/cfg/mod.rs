//! `CFG` block-list surgery for the [`Rewriter`](super::Rewriter).
//!
//! These methods add, split, and merge blocks of a [`CFG`](crate::CFG),
//! splice one CFG's blocks into another,
//! retarget control-flow edges, and insert or erase block arguments, either
//! together with the incoming edges that forward them or, when erasing, alone.
//! Like statement surgery they
//! maintain every derived mirror on each successful edit —
//! [`SSAInfo::uses`](crate::SSAInfo),
//! [`BlockInfo::predecessors`](crate::BlockInfo), the block-body summary
//! (`BlockInfo::statements`/`terminator`), and the CFG chain summary
//! ([`CFGInfo::blocks`](crate::node::CFGInfo)) — and check executable
//! preconditions before writing.
//!
//! They never leave a dangling reference. Erasing a block is rejected while a
//! surviving block branches to it or to a block nested in it, or a value it
//! defines is used outside it; merging a block into another is rejected while
//! a block other than the target branches to it
//! ([`RewriteError::BlockHasPredecessors`](super::RewriteError::BlockHasPredecessors)).
//! Retarget those edges and replace those uses first. Other CFG
//! well-formedness (terminators present, edge arguments matching block
//! arguments) may be broken between calls and is left to verification.
//!
//! Erasure tombstones eagerly: a block's arguments, statements, results, and
//! nested statement-owned bodies are marked deleted in one walk. Liveness
//! therefore stays a single per-item flag; nothing is "dead because its
//! parent is".
//!
//! Every block-level method requires its blocks to be members of a `CFG`
//! block list; statement-owned single-block bodies are rejected with
//! [`RewriteError::BlockNotInCfg`](super::RewriteError::BlockNotInCfg).
//! [`Rewriter::erase_block_arg`](super::Rewriter::erase_block_arg) with
//! [`Incoming::Keep`] accepts those too, as well as
//! [`Rewriter::new_block`](super::Rewriter::new_block) blocks that nothing
//! owns yet. Blocks are erased with
//! [`Rewriter::erase_body`](super::Rewriter::erase_body).

mod blocks;
mod edges;
mod helpers;
mod merge;
mod splice;
mod split;

pub use edges::Incoming;
