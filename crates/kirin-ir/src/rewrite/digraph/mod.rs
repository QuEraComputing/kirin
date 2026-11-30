//! `DiGraph` body surgery for the [`Rewriter`](super::Rewriter).
//!
//! A `DiGraph`'s petgraph mirrors its members' operands: one edge
//! `producer → consumer` per operand slot whose value is a result of another
//! member. The rewriter keeps it (and the member map beside it)
//! correct incrementally; there is no public edge API. Members are added at
//! [`InsertionPoint::DiGraph`](crate::InsertionPoint::DiGraph) and erased through
//! [`Rewriter::erase_statement`](super::Rewriter::erase_statement), or several
//! at once through
//! [`Rewriter::erase_digraph_members`](super::Rewriter::erase_digraph_members); yields are
//! edited with [`Rewriter::replace_yield`](super::Rewriter::replace_yield).

mod surgery;
mod topology;
