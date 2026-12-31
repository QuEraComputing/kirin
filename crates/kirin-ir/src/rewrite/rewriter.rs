//! Restricted in-place mutation layer over finalized IR.
//!
//! First slice of the rewrite engine described in
//! `docs/design/rewrite-engine.md`: a [`Rewriter`] that owns mutation of a
//! [`StageInfo`] and records every edit as a [`MutationEvent`].
//!
//! # What this layer does and does not guarantee
//!
//! Each method checks its own *executable* preconditions before writing, so a
//! rejected edit returns a [`RewriteError`] with the stage untouched. That is a
//! per-action property only — it is **not** a claim that the stage as a whole
//! stays valid. An accepted edit may leave the stage ill-typed, non-dominating,
//! or (see below) with desynchronized graph topology, because valid rewrites
//! often need several individually incomplete edits.
//!
//! Whole-stage usability is re-established at the *pass boundary*
//! [`Program::run_pass`](crate::Program::run_pass): it owns the stage for the duration of the
//! pass, then derives the expected metadata and compares it with what is
//! installed — it never repairs.
//!
//! A pass that errors, panics, or leaves a mirror stale yields a [`Quarantined`](crate::Quarantined)
//! stage instead of a usable one; there is no rollback, so edits already
//! applied are available for diagnosis only.
//!
//! Scope is operand/yield rewriting (including bulk result redirection through
//! [`Rewriter::replace_results`], and selective redirection through
//! [`Rewriter::replace_uses_if`] and
//! [`Rewriter::replace_all_uses_except_stmt`]), creating statements at an
//! [`InsertionPoint`](crate::InsertionPoint) in a block body or a graph
//! ([`Rewriter::create`], [`Rewriter::insert`]), block-body statement surgery
//! ([`Rewriter::erase_statement`], [`Rewriter::replace_statement`],
//! [`Rewriter::move_before`], [`Rewriter::move_after`],
//! [`Rewriter::splice_block_before`], [`Rewriter::splice_block_after`]), `CFG`
//! block-list surgery in the sibling `cfg` module (append/insert/erase/split/
//! merge blocks, [`Rewriter::splice_cfg_after`],
//! [`Rewriter::retarget_successor`], and block-argument insertion and
//! erasure), deep copies through [`Rewriter::clone_statement`] and
//! [`Rewriter::clone_cfg`], mapped through an [`IRMap`](crate::IRMap),
//! `DiGraph` yield editing in the sibling `digraph` module
//! ([`Rewriter::replace_yield`]), and `UnGraph` topology in the sibling
//! `ungraph` module; graph members are erased through
//! [`Rewriter::erase_statement`]. The rewriter **maintains** all four derived
//! mirrors incrementally on every edit — [`SSAInfo::uses`](crate::SSAInfo),
//! [`BlockInfo::predecessors`](crate::BlockInfo), the block-body summary
//! (`BlockInfo::statements`/`terminator`), and the CFG chain summary
//! (`CFGInfo::blocks`) — so they stay valid without a rebuild — and keeps each
//! graph's petgraph topology in step with member insertion and erasure and with
//! operand edits on its members. Deferred to later slices: full cross-block
//! dominance/visibility preflight. Inserted statements define results through
//! values pre-allocated with [`Rewriter::new_result`].
//!
//! # Graph bodies
//!
//! Operand edits keep each graph's petgraph in step: on a `DiGraph` member they
//! move the slot's edge, and on an `UnGraph` node they resync the wires the
//! slot leaves and joins. An `UnGraph` wire may be read by more than two node
//! slots mid-pass; such a wire has no edge, and
//! [`verify_derived`](crate::verify_derived) reports it as
//! [`Finding::UnGraphDegreeExceeded`](crate::Finding). A graph member cannot be
//! an anchor for a block-body insertion point
//! ([`RewriteError::NotInBlockBody`]); graph members are added with
//! [`InsertionPoint::DiGraph`](crate::InsertionPoint::DiGraph) and
//! [`InsertionPoint::UnGraph`](crate::InsertionPoint::UnGraph).
//!
//! Because value rewrites are index-driven (they consult and update
//! `SSAInfo::uses` rather than scanning), correctness depends on the use index
//! being accurate at entry — every mutation path must keep it in lockstep.
//! Inserting before a terminator likewise depends on `BlockInfo::statements`:
//! the terminator has no chain links, so its neighbour is read from the
//! chain's `tail`.
//! `BlockInfo::predecessors` is maintained differently: it is recomputed from
//! the statement's own `successors()`, so it does not depend on its own prior
//! accuracy. Direct arena writes that bypass the `Rewriter` desync the mirrors, and
//! `StageInfo::statement_arena_mut` is still public, so that bypass is
//! currently reachable.
//!
//! # Bodies of inserted statements
//!
//! An inserted statement becomes the parent of the bodies its definition
//! names. Each must be a body this `Rewriter` created that nothing owns yet:
//! one from [`Rewriter::new_block`], [`Rewriter::new_cfg`],
//! [`Rewriter::new_digraph`], [`Rewriter::new_ungraph`] or
//! [`Rewriter::clone_cfg`]. Such a body that
//! no statement owns when the `Rewriter` drops is tombstoned with everything
//! it holds, unless the drop follows a panic; [`Rewriter::erase_body`]
//! discards one earlier.
//!
//! Surgery uses arena tombstones: an erased statement or block is marked
//! deleted (its id stays stable and resolves to `None`), never physically
//! removed. Erasure is eager: the statement-owned blocks, `CFG`s, `DiGraph`s,
//! and `UnGraph`s nested in an erased statement or block are tombstoned with
//! it.

use std::collections::HashSet;
use std::fmt;

use indexmap::{IndexMap, IndexSet};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};

use crate::InsertionPoint;
use crate::arena::{GetInfo, GetInfoMut};
use smallvec::SmallVec;

use super::bodies::bodies_of;
use crate::{
    Block, BlockInfo, Body, CFG, DiGraph, Dialect, Port, SSAKind, SSAValue, StageInfo, Statement,
    StatementInfo, StatementParent, UnGraph, Use,
};

/// A structured record of one mutation performed through a [`Rewriter`].
///
/// Events are the typed replacement for a single "something changed" flag:
/// analyses can subscribe to the event kinds that invalidate them, and
/// worklist drivers can re-enqueue the statements named in the events.
///
/// Every statement this `Rewriter` makes records one
/// [`MutationEvent::CreatedStatement`]; every statement that dies records one
/// [`MutationEvent::ErasedStatement`], so in the log
/// [`Rewriter::into_events`] returns, each created statement is either still
/// alive or erased. Edits to detached code, such as a [`Rewriter::new_block`]
/// block no statement owns yet, record events like any other edit. Detached
/// code nothing placed is erased by `into_events`, which records the erasure
/// of its statements; a `Rewriter` dropped without `into_events` tombstones
/// that code too, but the log is dropped with it, so those erasures are never
/// seen. An id an event names may therefore be dead by the time the log is
/// read.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum MutationEvent {
    /// One or more operand slots of `stmt` were rewritten in place.
    ChangedOperands { stmt: Statement },
    /// Every use of `old` was replaced by `new`.
    ///
    /// Emitted once per [`Rewriter::replace_all_uses`] call, after the
    /// per-statement [`MutationEvent::ChangedOperands`] events it implies.
    ReplacedUses { old: SSAValue, new: SSAValue },
    /// A new statement was made: [`Rewriter::create`] made it in a block or
    /// graph (a `DiGraph` node, an `UnGraph` node, or an `UnGraph` edge
    /// statement), or [`Rewriter::clone_statement`] or
    /// [`Rewriter::clone_cfg`] copied it.
    ///
    /// Recorded once for every statement, so each is paired with the
    /// [`MutationEvent::ErasedStatement`] recorded when it dies. The copy
    /// [`Rewriter::clone_statement`] returns has no parent until
    /// [`Rewriter::insert`] places it, which records
    /// [`MutationEvent::PlacedStatement`]. The bodies of a copy record no
    /// [`MutationEvent::ChangedBlockList`],
    /// [`MutationEvent::ChangedDiGraphTopology`], or
    /// [`MutationEvent::ChangedUnGraphTopology`] of their own.
    ///
    /// Covers the bodies it names, which now have `stmt` as their parent; no
    /// separate [`MutationEvent::ChangedBodyNesting`] is recorded for them.
    CreatedStatement { stmt: Statement },
    /// A statement was tombstoned and removed from its block or graph.
    ///
    /// Recorded once for every statement that dies: one erased directly, each
    /// statement nested in it, each statement of an erased body, and each
    /// statement of a body that [`Rewriter::replace_statement`] drops. A
    /// statement nested in another is recorded before it. The bodies that die
    /// with them record no [`MutationEvent::ChangedBlockList`],
    /// [`MutationEvent::ChangedCfg`], [`MutationEvent::ChangedDiGraphTopology`],
    /// or [`MutationEvent::ChangedUnGraphTopology`] of their own.
    ///
    /// `parent` is where `stmt` was when it died: the block or graph that
    /// held it, or `None` if it had none, such as detached code never placed.
    ErasedStatement {
        stmt: Statement,
        parent: Option<StatementParent>,
    },
    /// A statement's definition was swapped in place (same id and results).
    ReplacedStatement { stmt: Statement },
    /// Blocks were added to, removed from, or moved within `cfg`'s block list.
    ChangedBlockList { cfg: CFG },
    /// Control-flow edges or block arguments of blocks in `cfg` changed.
    ChangedCfg { cfg: CFG },
    /// `block`'s terminator was set (and with it the block's outgoing edges).
    ChangedTerminator { block: Block },
    /// Nodes or edges of `graph`'s topology changed. Recorded at most once per
    /// graph per [`Rewriter`] call.
    ChangedDiGraphTopology { graph: DiGraph },
    /// One or more yield slots of `graph` were rewritten in place. Recorded at
    /// most once per graph per [`Rewriter`] call.
    ChangedDiGraphYields { graph: DiGraph },
    /// Members or edges of `graph`'s topology changed: a node or edge
    /// statement was added or removed, or a wire's endpoints changed. Recorded
    /// at most once per graph per [`Rewriter`] call.
    ChangedUnGraphTopology { graph: UnGraph },
    /// `owner`'s definition was replaced with one naming different bodies:
    /// the bodies it dropped were tombstoned with everything nested in them
    /// (each statement in them records [`MutationEvent::ErasedStatement`]),
    /// and the bodies it gained now have `owner` as their parent.
    ChangedBodyNesting { owner: Statement },
    /// Arguments of `block`, a body owned by a statement or a
    /// [`Rewriter::new_block`] block that nothing owns yet, changed.
    ChangedBlockArguments { block: Block },
    /// `stmt`, a statement that already existed, was put at a new place,
    /// keeping its id, results, uses and nested bodies:
    /// [`Rewriter::move_before`] or [`Rewriter::move_after`] moved it within
    /// block bodies; [`Rewriter::splice_block_before`],
    /// [`Rewriter::splice_block_after`], [`Rewriter::split_block`] or
    /// [`Rewriter::merge_blocks`] moved it to another block, recording one
    /// per moved statement; or [`Rewriter::insert`] placed it, detached until
    /// then, in a block or graph.
    PlacedStatement { stmt: Statement },
    /// Every statement of `source`, except its terminator, was moved into
    /// `dest`, keeping their ids, results, uses and nested bodies. Recorded
    /// after one [`MutationEvent::PlacedStatement`] per moved statement.
    SplicedBlock { source: Block, dest: Block },
    /// Every block of `source` was moved into `dest`, keeping their ids,
    /// arguments, statements and edges. Recorded after the
    /// [`MutationEvent::ChangedBlockList`] of both CFGs.
    SplicedCfg { source: CFG, dest: CFG },
    /// The type of the live value `value` was changed by
    /// [`Rewriter::set_ssa_type`]; its id, kind and uses are unchanged.
    ChangedType { value: SSAValue },
}

/// An illegal mutation rejected by a [`Rewriter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RewriteError {
    /// [`Rewriter::create`] or [`Rewriter::insert`] could not place a
    /// statement at `insertion_pt`, for `reason`: the anchor, block or graph
    /// it names is not a valid place, or the statement does not fit there.
    CannotInsert {
        insertion_pt: InsertionPoint,
        reason: Box<RewriteError>,
    },
    /// The statement ID does not resolve to a live statement in this stage.
    UnknownStatement(Statement),
    /// The SSA value ID does not resolve to a live value in this stage.
    UnknownValue(SSAValue),
    /// The block ID does not resolve to a live block in this stage.
    UnknownBlock(Block),
    /// The operand index is out of range for the statement's operand list.
    OperandIndexOutOfRange { stmt: Statement, index: usize },
    /// The statement's parent is not a block body. Erasing/inserting relative to
    /// `DiGraph`/`UnGraph`-owned statements needs graph surgery, deferred to a
    /// later slice. `replace_with_fewer_results` also returns it for an
    /// `UnGraph` member, whose results are wires.
    NotInBlockBody(Statement),
    /// The statement defines results that are still used elsewhere, so erasing it
    /// would leave dangling uses. Replace those uses first.
    StatementResultsInUse(Statement),
    /// Nothing can follow a block's terminator, so
    /// [`InsertionPoint::After`](crate::InsertionPoint::After) and `move_after`
    /// cannot anchor on one. (`Before` can: it means the end of the chain.)
    AnchorIsTerminator(Statement),
    /// The inserted or moved statement is a terminator where a non-terminator
    /// is required: [`InsertionPoint::Before`](crate::InsertionPoint::Before) /
    /// [`After`](crate::InsertionPoint::After) /
    /// [`BeforeTerminator`](crate::InsertionPoint::BeforeTerminator) and
    /// `move_before`/`move_after`
    /// do not splice terminators into a block's statement list (use
    /// [`InsertionPoint::Terminator`](crate::InsertionPoint::Terminator) on a
    /// block that has none), and graphs have no terminators. The counterpart of
    /// [`RewriteError::ExpectedTerminator`].
    UnexpectedTerminator,
    /// [`Rewriter::insert`] was given a statement that is not a detached
    /// statement of this `Rewriter`: one already in the IR, or already
    /// inserted.
    NotDetached(Statement),
    /// The inserted or replacement definition is a non-terminator that carries
    /// successors. Only a block's terminator may transfer control, so such a
    /// statement would add edges the predecessor mirror does not count.
    NonTerminatorWithSuccessors,
    /// [`InsertionPoint::Terminator`](crate::InsertionPoint::Terminator) names
    /// a block that already has a terminator.
    BlockHasTerminator(Block),
    /// A statement for
    /// [`InsertionPoint::Terminator`](crate::InsertionPoint::Terminator)
    /// declares results; a terminator ends its block, so nothing could use
    /// them.
    CannotInsertTerminatorWithResults,
    /// A result slot of the definition passed to [`Rewriter::create`] holds a
    /// value that is not a fresh [`Rewriter::new_result`] of this `Rewriter`:
    /// it is an existing or already bound value, or it fills two slots.
    ResultNotFresh(SSAValue),
    /// A result list did not line up one-for-one with the statement's results:
    /// a `replace_statement` definition changed the result count (which would
    /// orphan or invent result SSA values), a `replace_with_fewer_results`
    /// definition did not have one result per kept result, or a
    /// `replace_results` call did not supply exactly one replacement per
    /// result.
    ResultArityMismatch {
        stmt: Statement,
        expected: usize,
        found: usize,
    },
    /// A result index is out of range for the statement's result list.
    ResultIndexOutOfRange { stmt: Statement, index: usize },
    /// Dropping the result would leave dangling uses, including one by the
    /// replacement itself. Replace them first.
    ResultInUse { stmt: Statement, index: usize },
    /// A `replace_statement` changed terminator-ness, which would desync the
    /// block's terminator cache. The replacement must match the original.
    TerminatorKindMismatch(Statement),
    /// The CFG ID does not resolve to a live CFG in this stage.
    UnknownCfg(CFG),
    /// The `DiGraph` ID does not resolve to a live `DiGraph` in this stage.
    UnknownDiGraph(DiGraph),
    /// The yield index is out of range for the `DiGraph`'s yield list.
    YieldIndexOutOfRange { graph: DiGraph, index: usize },
    /// The statement is not a live member of the `DiGraph`.
    NotDiGraphMember { stmt: Statement, graph: DiGraph },
    /// The `UnGraph` ID does not resolve to a live `UnGraph` in this stage.
    UnknownUnGraph(UnGraph),
    /// An inserted edge statement has operands. A wire only connects the nodes
    /// that read it; it consumes no values.
    EdgeStatementWithOperands,
    /// A `replace_statement` on an `UnGraph` member changed whether it is an
    /// edge statement. Nodes and edge statements are stored differently, so
    /// the replacement must keep the original's role.
    EdgeRoleMismatch(Statement),
    /// A definition passed to `create` or `replace_statement`, or
    /// `erase_body`, names a body that does not resolve to a live body in
    /// this stage.
    UnknownBody(Body),
    /// A definition passed to `create` or `replace_statement` names a body
    /// that belongs to another statement or, for a block, to a CFG; a body has
    /// one owner. Also returned by `erase_body` for a body a statement owns:
    /// erase or replace the statement instead.
    BodyOwnedElsewhere(Body),
    /// A definition passed to `create` or `replace_statement` names the same
    /// body in two fields.
    BodyListedTwice(Body),
    /// A definition passed to `create` or `replace_statement` names a body
    /// that contains the statement (for `create`, the block or graph its
    /// insertion point is in), which would make the statement its own
    /// ancestor.
    BodyEnclosesOwner(Body),
    /// `move_before`/`move_after` was given an anchor nested in the moved
    /// statement's own bodies, which would make the statement its own
    /// ancestor.
    MovedIntoItself { stmt: Statement, anchor: Statement },
    /// [`Rewriter::insert`] was given an insertion point nested in the
    /// statement's own bodies, which would make the statement its own
    /// ancestor.
    InsertedIntoItself(Statement),
    /// `splice_block_before`/`splice_block_after` was given an anchor in
    /// `source` or nested in one of its statements, which would place a
    /// spliced statement next to or inside itself.
    SplicedIntoItself { source: Block, anchor: Statement },
    /// `splice_cfg_after` was given an anchor block in `source` or nested in
    /// one of its blocks, which would place `source`'s blocks inside
    /// themselves.
    CfgSplicedIntoItself { source: CFG, anchor: Block },
    /// A definition passed to `create` or `replace_statement` names, or
    /// `erase_body` or `erase_block_arg` with `Incoming::Keep` is given, a
    /// body that nothing owns but this `Rewriter` did not create, such as one
    /// the builder left unowned. Only bodies from `new_block`, `new_cfg`,
    /// `new_digraph`, `new_ungraph` and `clone_cfg` can be adopted or edited
    /// on their own.
    BodyNotDetached(Body),
    /// Erasing the graph that declares this port would leave dangling uses.
    /// Replace them first.
    PortInUse(Port),
    /// The block is not part of a CFG's block list (it is a statement-owned
    /// single-block body, or detached), so block-list surgery cannot apply.
    BlockNotInCfg(Block),
    /// The block belongs to a different CFG than the operation's CFG.
    CfgMismatch { block: Block, expected: CFG },
    /// `merge_blocks` was asked to merge a block into itself.
    CannotMergeBlockIntoItself(Block),
    /// A statement for
    /// [`InsertionPoint::Terminator`](crate::InsertionPoint::Terminator) is not
    /// a terminator.
    ExpectedTerminator,
    /// A list of values did not line up one-for-one with a block's arguments.
    BlockArgumentArityMismatch {
        block: Block,
        expected: usize,
        found: usize,
    },
    /// A block-argument index is out of range for the block's argument list
    /// (for insertion, past its end).
    BlockArgumentIndexOutOfRange { block: Block, index: usize },
    /// Dropping the block argument would leave dangling uses. Replace them first.
    BlockArgumentInUse { block: Block, index: usize },
    /// Removing `block` would leave `pred`'s edges into it dangling. Retarget
    /// them first.
    BlockHasPredecessors { block: Block, pred: Block },
    /// A `merge_blocks` replacement is one of the merged block's own
    /// arguments, which the merge deletes.
    ReplacementIsMergedArgument { block: Block, value: SSAValue },
    /// `stmt` branches to a block through successor position `successor`, but
    /// its [`BranchStatement`](crate::BranchStatement) returns `None` for that
    /// edge. This means the dialect breaks the `BranchStatement` contract.
    NoSuccessorOperands { stmt: Statement, successor: usize },
    /// The operand list `stmt` forwards on successor `successor` has no slot at
    /// `index` (for insertion, `index` is past its end).
    SuccessorOperandIndexOutOfRange {
        stmt: Statement,
        successor: usize,
        index: usize,
    },
}

impl fmt::Display for RewriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RewriteError::UnknownStatement(stmt) => {
                write!(
                    f,
                    "statement {stmt:?} is not a live statement in this stage"
                )
            }
            RewriteError::CannotInsert {
                insertion_pt,
                reason,
            } => {
                write!(f, "cannot insert at {insertion_pt:?}: {reason}")
            }
            RewriteError::UnknownValue(value) => {
                write!(f, "SSA value {value} is not a live value in this stage")
            }
            RewriteError::UnknownBlock(block) => {
                write!(f, "block {block:?} is not a live block in this stage")
            }
            RewriteError::OperandIndexOutOfRange { stmt, index } => {
                write!(
                    f,
                    "operand index {index} is out of range for statement {stmt:?}"
                )
            }
            RewriteError::NotInBlockBody(stmt) => {
                write!(f, "statement {stmt:?} is not owned by a block body")
            }
            RewriteError::StatementResultsInUse(stmt) => {
                write!(
                    f,
                    "statement {stmt:?} has results that are still used; replace them first"
                )
            }
            RewriteError::AnchorIsTerminator(stmt) => {
                write!(f, "cannot insert after terminator {stmt:?}")
            }
            RewriteError::NotDetached(stmt) => {
                write!(
                    f,
                    "{stmt:?} is not a detached statement built by this rewriter"
                )
            }
            RewriteError::UnexpectedTerminator => {
                write!(
                    f,
                    "expected a non-terminator: terminators are only inserted as a block's terminator, and are not moved"
                )
            }
            RewriteError::BlockHasTerminator(block) => {
                write!(f, "block {block:?} already has a terminator")
            }
            RewriteError::CannotInsertTerminatorWithResults => {
                write!(f, "cannot insert a terminator that defines results")
            }
            RewriteError::ResultNotFresh(value) => {
                write!(
                    f,
                    "result {value} is not a fresh, unbound value from new_result"
                )
            }
            RewriteError::ResultArityMismatch {
                stmt,
                expected,
                found,
            } => {
                write!(
                    f,
                    "replacement for {stmt:?} has {found} results, expected {expected}"
                )
            }
            RewriteError::ResultIndexOutOfRange { stmt, index } => {
                write!(
                    f,
                    "result index {index} is out of range for statement {stmt:?}"
                )
            }
            RewriteError::ResultInUse { stmt, index } => {
                write!(
                    f,
                    "result {index} of statement {stmt:?} is still used; replace it first"
                )
            }
            RewriteError::TerminatorKindMismatch(stmt) => {
                write!(
                    f,
                    "replacement for {stmt:?} changes terminator-ness of the statement"
                )
            }
            RewriteError::UnknownCfg(cfg) => {
                write!(f, "CFG {cfg:?} is not a live CFG in this stage")
            }
            RewriteError::UnknownDiGraph(graph) => {
                write!(f, "DiGraph {graph} is not a live DiGraph in this stage")
            }
            RewriteError::UnknownUnGraph(graph) => {
                write!(f, "UnGraph {graph} is not a live UnGraph in this stage")
            }
            RewriteError::EdgeStatementWithOperands => {
                write!(f, "an edge statement cannot have operands")
            }
            RewriteError::EdgeRoleMismatch(stmt) => {
                write!(
                    f,
                    "replacement for {stmt:?} changes whether it is an UnGraph edge statement"
                )
            }
            RewriteError::UnknownBody(body) => {
                write!(f, "body {body:?} is not a live body in this stage")
            }
            RewriteError::BodyNotDetached(body) => {
                write!(f, "body {body:?} was not created by this rewriter")
            }
            RewriteError::PortInUse(port) => {
                write!(
                    f,
                    "port {port:?} is still used outside its graph; replace those uses first"
                )
            }
            RewriteError::BodyOwnedElsewhere(body) => {
                write!(f, "body {body:?} already belongs to something else")
            }
            RewriteError::BodyListedTwice(body) => {
                write!(f, "the definition names body {body:?} twice")
            }
            RewriteError::BodyEnclosesOwner(body) => {
                write!(
                    f,
                    "the definition names body {body:?}, which encloses the statement"
                )
            }
            RewriteError::MovedIntoItself { stmt, anchor } => {
                write!(
                    f,
                    "cannot move {stmt:?} next to {anchor:?}, which is nested in it"
                )
            }
            RewriteError::InsertedIntoItself(stmt) => {
                write!(f, "{stmt:?} would be inserted into its own body")
            }
            RewriteError::SplicedIntoItself { source, anchor } => {
                write!(
                    f,
                    "cannot splice {source:?} next to {anchor:?}, which is in it"
                )
            }
            RewriteError::CfgSplicedIntoItself { source, anchor } => {
                write!(
                    f,
                    "cannot splice {source:?} after {anchor:?}, which is in it"
                )
            }
            RewriteError::YieldIndexOutOfRange { graph, index } => {
                write!(f, "yield index {index} is out of range for DiGraph {graph}")
            }
            RewriteError::NotDiGraphMember { stmt, graph } => {
                write!(f, "{stmt:?} is not a live member of DiGraph {graph}")
            }
            RewriteError::BlockNotInCfg(block) => {
                write!(f, "block {block:?} is not part of a CFG block list")
            }
            RewriteError::CfgMismatch { block, expected } => {
                write!(f, "block {block:?} does not belong to CFG {expected:?}")
            }
            RewriteError::CannotMergeBlockIntoItself(block) => {
                write!(f, "cannot merge block {block:?} into itself")
            }
            RewriteError::ExpectedTerminator => {
                write!(f, "the definition must be a terminator")
            }
            RewriteError::NonTerminatorWithSuccessors => {
                write!(f, "only a terminator may carry successors")
            }
            RewriteError::BlockArgumentArityMismatch {
                block,
                expected,
                found,
            } => {
                write!(
                    f,
                    "block {block:?} has {expected} arguments, but {found} values were given"
                )
            }
            RewriteError::BlockArgumentIndexOutOfRange { block, index } => {
                write!(
                    f,
                    "argument index {index} is out of range for block {block:?}"
                )
            }
            RewriteError::NoSuccessorOperands { stmt, successor } => {
                write!(
                    f,
                    "{stmt:?} gives no operand list on successor {successor}, breaking the BranchStatement contract"
                )
            }
            RewriteError::SuccessorOperandIndexOutOfRange {
                stmt,
                successor,
                index,
            } => {
                write!(
                    f,
                    "operand index {index} is out of range for successor {successor} of {stmt:?}"
                )
            }
            RewriteError::ReplacementIsMergedArgument { block, value } => {
                write!(
                    f,
                    "replacement {value} is an argument of {block:?}, which the merge deletes"
                )
            }
            RewriteError::BlockArgumentInUse { block, index } => {
                write!(
                    f,
                    "argument {index} of block {block:?} is still used; replace it first"
                )
            }
            RewriteError::BlockHasPredecessors { block, pred } => {
                write!(
                    f,
                    "block {pred:?} still branches to block {block:?}; retarget its edges first"
                )
            }
        }
    }
}

impl std::error::Error for RewriteError {}

/// The mutation entry point for finalized IR.
///
/// All rewrite edits flow through a `Rewriter` so redundant IR metadata
/// (use information, list links, caches) is maintained in one place and every
/// edit is recorded as a [`MutationEvent`].
pub struct Rewriter<'a, L: Dialect> {
    pub(super) stage: &'a mut StageInfo<L>,
    pub(super) events: Vec<MutationEvent>,
    /// Values from [`Rewriter::new_result`] not yet bound to a statement, with
    /// their types. Their arena slots stay empty until bound.
    pub(super) unbound_ssa_results: FxHashMap<SSAValue, L::Type>,
    /// Bodies this `Rewriter` created, such as [`Rewriter::new_block`]
    /// blocks and [`Rewriter::clone_cfg`] copies, that no statement owns yet.
    /// They are tombstoned if never adopted, including a copy emptied by
    /// [`Rewriter::splice_cfg_after`].
    pub(super) unowned_bodies: FxHashSet<Body>,
    /// Leave detached code in place on drop, set after a caught panic.
    pub(super) keep_detached_on_drop: bool,
    /// Detached statements, with no parent, not inserted yet. They are
    /// tombstoned if never inserted.
    pub(super) detached: FxHashSet<Statement>,
}

impl<'a, L: Dialect> Rewriter<'a, L> {
    pub fn new(stage: &'a mut StageInfo<L>) -> Self {
        Self {
            stage,
            events: Vec::new(),
            unbound_ssa_results: FxHashMap::default(),
            unowned_bodies: FxHashSet::default(),
            keep_detached_on_drop: false,
            detached: FxHashSet::default(),
        }
    }

    /// Read-only view of the stage being rewritten.
    pub fn stage(&self) -> &StageInfo<L> {
        self.stage
    }

    /// Events recorded so far, in application order.
    pub fn events(&self) -> &[MutationEvent] {
        &self.events
    }

    /// End the rewrite and return every event it recorded, in application
    /// order. The log only grows while the `Rewriter` lives, so a position in
    /// [`events`](Self::events) stays valid until then.
    ///
    /// First tombstones the detached code nothing placed: statements no
    /// [`Rewriter::insert`] placed, [`Rewriter::new_block`] blocks no
    /// statement owns, and detached CFGs such as an unadopted
    /// [`Rewriter::clone_cfg`] copy. The log then ends with an
    /// [`MutationEvent::ErasedStatement`] for each statement in that code.
    /// After a panic the pass boundary caught, the detached code is left in
    /// place for inspection instead, and nothing is recorded for it.
    pub fn into_events(mut self) -> Vec<MutationEvent> {
        self.tombstone_detached();
        std::mem::take(&mut self.events)
    }

    /// Whether this rewriter has edited the stage.
    pub fn edited(&self) -> bool {
        !self.events.is_empty()
    }

    /// The live statement `stmt`, or [`RewriteError::UnknownStatement`] for a
    /// deleted or unknown id.
    pub(super) fn live_statement(
        &self,
        stmt: Statement,
    ) -> Result<&StatementInfo<L>, RewriteError> {
        stmt.get_info(self.stage)
            .map(|item| &**item)
            .ok_or(RewriteError::UnknownStatement(stmt))
    }

    /// The live block `block`, or [`RewriteError::UnknownBlock`] for a
    /// deleted or unknown id.
    pub(super) fn live_block(&self, block: Block) -> Result<&BlockInfo<L>, RewriteError> {
        block
            .get_info(self.stage)
            .map(|item| &**item)
            .ok_or(RewriteError::UnknownBlock(block))
    }

    /// Rewrite the `index`-th operand of `stmt` to `value`, returning the
    /// previous operand.
    ///
    /// Maintains the def-use index: the `{stmt, index}` use moves from the
    /// previous operand's [`SSAInfo::uses`](crate::SSAInfo) to `value`'s.
    /// Writing the value already in the slot is a no-op and records no event.
    pub fn replace_operand(
        &mut self,
        stmt: Statement,
        index: usize,
        value: impl Into<SSAValue>,
    ) -> Result<SSAValue, RewriteError> {
        let value: SSAValue = value.into();
        if value.get_info(self.stage).is_none() {
            return Err(RewriteError::UnknownValue(value));
        }
        let (parent, old) = {
            let item = self.live_statement(stmt)?;
            let old = *item
                .definition
                .arguments()
                .nth(index)
                .ok_or(RewriteError::OperandIndexOutOfRange { stmt, index })?;
            (item.parent, old)
        };
        if old == value {
            return Ok(old);
        }
        // An UnGraph node's slot may leave one wire and join another.
        let wires = match parent {
            Some(StatementParent::UnGraph(graph)) => self.snapshot_wires(graph, [old, value]),
            _ => Default::default(),
        };

        if let Some(slot) = stmt
            .get_info_mut(self.stage)
            .and_then(|item| item.definition.arguments_mut().nth(index))
        {
            *slot = value;
        }
        // Maintain the def-use index: this operand slot no longer reads `old`,
        // it now reads `value`.
        let site = Use::StatementOperand { stmt, index };
        remove_use(self.stage, old, site);
        add_use(self.stage, value, site);
        self.events.push(MutationEvent::ChangedOperands { stmt });
        match parent {
            Some(StatementParent::DiGraph(graph))
                if self.retarget_operand_edge(graph, stmt, old, value) =>
            {
                self.events
                    .push(MutationEvent::ChangedDiGraphTopology { graph });
            }
            Some(StatementParent::UnGraph(graph)) if self.resync_wires(graph, wires) => {
                self.events
                    .push(MutationEvent::ChangedUnGraphTopology { graph });
            }
            _ => {}
        }
        Ok(old)
    }

    /// Replace every use of `old` with `new` across the stage, returning the
    /// number of use slots rewritten. Replacing a value with itself is a no-op
    /// returning `Ok(0)`.
    ///
    /// Index-driven: reads `old`'s [`SSAInfo::uses`](crate::SSAInfo) to visit
    /// exactly the slots that read `old` — statement operands **and `DiGraph`
    /// body yields** — rewrites each in place, then transfers those use records
    /// so `old` ends with an empty use list and `new` absorbs them. The
    /// def-use index stays valid; no rebuild is needed.
    ///
    /// Records one [`MutationEvent::ChangedOperands`] per statement whose
    /// operands changed, followed by a single [`MutationEvent::ReplacedUses`]
    /// if any slot was rewritten. (Yield-only rewrites are counted and covered
    /// by `ReplacedUses`, but have no dedicated granular event yet.)
    pub fn replace_all_uses(
        &mut self,
        old: impl Into<SSAValue>,
        new: impl Into<SSAValue>,
    ) -> Result<usize, RewriteError> {
        let old: SSAValue = old.into();
        let new: SSAValue = new.into();
        if old.get_info(self.stage).is_none() {
            return Err(RewriteError::UnknownValue(old));
        }
        if new.get_info(self.stage).is_none() {
            return Err(RewriteError::UnknownValue(new));
        }
        if old == new {
            return Ok(0);
        }
        Ok(self.redirect_uses(&[(old, new)]))
    }

    /// Replace the uses of `old` that `select` accepts with `new`, returning
    /// the number of use slots rewritten. Replacing a value with itself is a
    /// no-op returning `Ok(0)`.
    ///
    /// `select` is called with the stage and each use site of `old` (a
    /// statement operand or a `DiGraph` yield slot), all before anything is
    /// written, so it sees the stage unchanged and can look up the using
    /// statement, e.g. its parent block. The sites it rejects stay uses of
    /// `old`. Otherwise this is [`Rewriter::replace_all_uses`] restricted to
    /// the selected sites.
    ///
    /// Rejects, leaving the stage untouched, if `old` or `new` is unknown.
    /// Records the events of [`Rewriter::replace_all_uses`] for the rewritten
    /// slots, except that [`MutationEvent::ReplacedUses`] is recorded only if
    /// `select` accepted every use, since it promises that every use of `old`
    /// moved.
    pub fn replace_uses_if(
        &mut self,
        old: impl Into<SSAValue>,
        new: impl Into<SSAValue>,
        select: impl FnMut(&StageInfo<L>, Use) -> bool,
    ) -> Result<usize, RewriteError> {
        let old: SSAValue = old.into();
        let new: SSAValue = new.into();
        if old.get_info(self.stage).is_none() {
            return Err(RewriteError::UnknownValue(old));
        }
        if new.get_info(self.stage).is_none() {
            return Err(RewriteError::UnknownValue(new));
        }
        if old == new {
            return Ok(0);
        }
        Ok(self.redirect_uses_where(&[(old, new)], select))
    }

    /// Replace every use of `old` with `new` except `except`'s own operands,
    /// returning the number of use slots rewritten.
    ///
    /// Only `except`'s operands are kept: uses by statements nested in its
    /// bodies are replaced (for those, use [`Rewriter::replace_uses_if`]).
    /// Rejects, leaving the stage untouched, if `old`, `new` or `except` is
    /// unknown. Records the events of [`Rewriter::replace_uses_if`].
    pub fn replace_all_uses_except_stmt(
        &mut self,
        old: impl Into<SSAValue>,
        new: impl Into<SSAValue>,
        except: Statement,
    ) -> Result<usize, RewriteError> {
        self.replace_all_uses_except_stmts(old, new, &[except])
    }

    /// [`Rewriter::replace_all_uses_except_stmt`] keeping the operands of every
    /// statement in `except`.
    pub fn replace_all_uses_except_stmts(
        &mut self,
        old: impl Into<SSAValue>,
        new: impl Into<SSAValue>,
        except: &[Statement],
    ) -> Result<usize, RewriteError> {
        for &stmt in except {
            self.live_statement(stmt)?;
        }
        self.replace_uses_if(old, new, |_, site| match site {
            Use::StatementOperand { stmt, .. } => !except.contains(&stmt),
            Use::DiGraphYield { .. } => true,
        })
    }

    /// Redirect **every** result of `stmt` at once, one replacement per result
    /// in result order, exact arity required.
    ///
    /// This is the primitive multi-result rewrites need: CSE finds a duplicate
    /// statement, points all of its results at the original's results, then
    /// erases the duplicate. Hand-writing that as a loop of
    /// [`Rewriter::replace_all_uses`] calls over index-matched pairs is the
    /// error-prone path, so it must not be the convenient one.
    ///
    /// Arity is unchanged — this rewrites *uses* only, never the statement's own
    /// result list. Substitution is simultaneous, not sequential: every slot is
    /// rewritten against the use lists as they stand on entry, so naming one of
    /// `stmt`'s own results as a replacement redirects the two independently
    /// instead of chaining. A pair whose replacement is the result itself is a
    /// no-op.
    ///
    /// Rejects — leaving the stage untouched — if `stmt` is unknown, any
    /// replacement is not live, or `replacements` does not have exactly one
    /// entry per result. Records the same events as `replace_all_uses`: one
    /// [`MutationEvent::ChangedOperands`] per affected statement, then one
    /// [`MutationEvent::ReplacedUses`] per result that had uses to rewrite.
    pub fn replace_results(
        &mut self,
        stmt: Statement,
        replacements: &[SSAValue],
    ) -> Result<(), RewriteError> {
        let results: Vec<SSAValue> = {
            let item = self.live_statement(stmt)?;
            item.definition
                .results()
                .map(|r| SSAValue::from(*r))
                .collect()
        };
        if replacements.len() != results.len() {
            return Err(RewriteError::ResultArityMismatch {
                stmt,
                expected: results.len(),
                found: replacements.len(),
            });
        }
        for &new in replacements {
            if new.get_info(self.stage).is_none() {
                return Err(RewriteError::UnknownValue(new));
            }
        }

        let pairs: Vec<(SSAValue, SSAValue)> = results
            .into_iter()
            .zip(replacements.iter().copied())
            .filter(|(old, new)| old != new)
            .collect();
        self.redirect_uses(&pairs);
        Ok(())
    }

    /// Simultaneously substitute each `old` with its paired `new` across every
    /// use slot, returning the number of slots rewritten.
    ///
    /// Every id must already be checked live and every pair must be
    /// non-trivial. Distinct values have disjoint use lists, so each slot is
    /// rewritten exactly once — and because the use lists are snapshotted
    /// before any write and cleared before any transfer, a value that is both
    /// replaced and a replacement ends up with exactly the sites redirected
    /// *to* it. A sequential loop would instead let a later pair carry away the
    /// sites an earlier one just moved.
    pub(super) fn redirect_uses(&mut self, pairs: &[(SSAValue, SSAValue)]) -> usize {
        self.redirect_uses_where(pairs, |_, _| true)
    }

    /// [`Rewriter::redirect_uses`], rewriting only the use sites `select`
    /// accepts. `select` sees every site before anything is written. The
    /// sites it rejects stay uses of `old`.
    fn redirect_uses_where(
        &mut self,
        pairs: &[(SSAValue, SSAValue)],
        mut select: impl FnMut(&StageInfo<L>, Use) -> bool,
    ) -> usize {
        // Snapshot the selected use sites so we can mutate the arenas while
        // walking them (the borrows of the `old` infos end here).
        let sites: Vec<Vec<Use>> = pairs
            .iter()
            .map(|(old, _)| {
                old.get_info(self.stage)
                    .map(|info| info.uses().to_vec())
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|&site| select(self.stage, site))
                    .collect()
            })
            .collect();

        // Snapshot the wires of each UnGraph whose node slots move, so their
        // edges can be resynced once the use records have moved too. The sites
        // of one value may lie in several UnGraphs; insertion order keeps the
        // events deterministic, and the sets drop repeated values.
        let mut ungraph_values: IndexMap<
            UnGraph,
            IndexSet<SSAValue, FxBuildHasher>,
            FxBuildHasher,
        > = IndexMap::default();
        for (&(old, new), sites) in pairs.iter().zip(&sites) {
            for &site in sites {
                let Use::StatementOperand { stmt, .. } = site else {
                    continue;
                };
                let parent = stmt.get_info(self.stage).and_then(|item| item.parent);
                if let Some(StatementParent::UnGraph(graph)) = parent {
                    ungraph_values.entry(graph).or_default().extend([old, new]);
                }
            }
        }
        let wire_snapshots: Vec<_> = ungraph_values
            .into_iter()
            .map(|(graph, values)| (graph, self.snapshot_wires(graph, values)))
            .collect();

        // Rewrite the slots, keeping the sites that actually applied — a stale
        // site names a statement or graph that has since been tombstoned.
        let mut changed_stmts: IndexSet<Statement, FxBuildHasher> = IndexSet::default();
        let mut changed_graphs: IndexSet<DiGraph, FxBuildHasher> = IndexSet::default();
        let mut changed_topologies: IndexSet<DiGraph, FxBuildHasher> = IndexSet::default();
        let mut moved: Vec<Vec<Use>> = Vec::with_capacity(pairs.len());
        for (&(old, new), sites) in pairs.iter().zip(&sites) {
            let mut applied: Vec<Use> = Vec::with_capacity(sites.len());
            for &site in sites {
                let ok = match site {
                    Use::StatementOperand { stmt, index } => {
                        let Some(item) = stmt.get_info_mut(self.stage) else {
                            continue;
                        };
                        let parent = item.parent;
                        let Some(slot) = item.definition.arguments_mut().nth(index) else {
                            continue;
                        };
                        *slot = new;
                        changed_stmts.insert(stmt);
                        if let Some(StatementParent::DiGraph(graph)) = parent
                            && self.retarget_operand_edge(graph, stmt, old, new)
                        {
                            changed_topologies.insert(graph);
                        }
                        true
                    }
                    Use::DiGraphYield { graph, index } => {
                        let ok = graph
                            .get_info_mut(self.stage)
                            .and_then(|item| item.yields_mut().get_mut(index))
                            .map(|slot| *slot = new)
                            .is_some();
                        if ok {
                            changed_graphs.insert(graph);
                        }
                        ok
                    }
                };
                if ok {
                    applied.push(site);
                }
            }
            moved.push(applied);
        }

        // Transfer the use records in two phases: drop every moved list before
        // installing any of them, so a value appearing on both sides of the
        // substitution keeps only the sites redirected to it. A selected site
        // that no longer applied was stale, and is dropped too. Whether `old`
        // is left with no uses is read here, before any replacement gains its
        // sites: a value can be both.
        let mut emptied: Vec<bool> = Vec::with_capacity(pairs.len());
        for (&(old, _), sites) in pairs.iter().zip(&sites) {
            let Some(info) = self.stage.ssas.get_mut(old).and_then(|item| item.as_mut()) else {
                emptied.push(false);
                continue;
            };
            let uses = info.uses_mut();
            // `sites` is a subset of `uses`; only the selected sites are dropped.
            self.stage
                .positions
                .retain(crate::Id::from(old).raw(), uses, sites);
            emptied.push(uses.is_empty());
        }
        for (&(_, new), moved) in pairs.iter().zip(&moved) {
            if !moved.is_empty()
                && let Some(info) = self.stage.ssas.get_mut(new).and_then(|item| item.as_mut())
            {
                self.stage
                    .positions
                    .extend(crate::Id::from(new).raw(), info.uses_mut(), moved);
            }
        }
        let mut changed_ungraphs: Vec<UnGraph> = Vec::new();
        for (graph, wires) in wire_snapshots {
            if self.resync_wires(graph, wires) {
                changed_ungraphs.push(graph);
            }
        }

        for stmt in changed_stmts {
            self.events.push(MutationEvent::ChangedOperands { stmt });
        }
        for graph in changed_topologies {
            self.events
                .push(MutationEvent::ChangedDiGraphTopology { graph });
        }
        for graph in changed_ungraphs {
            self.events
                .push(MutationEvent::ChangedUnGraphTopology { graph });
        }
        for graph in changed_graphs {
            self.events
                .push(MutationEvent::ChangedDiGraphYields { graph });
        }
        // `ReplacedUses` promises every use of `old` moved; a partial
        // redirection is covered by the events above only.
        for ((&(old, new), moved), &emptied) in pairs.iter().zip(&moved).zip(&emptied) {
            if !moved.is_empty() && emptied {
                self.events.push(MutationEvent::ReplacedUses { old, new });
            }
        }
        moved.iter().map(Vec::len).sum()
    }

    /// Erase `stmt`: tombstone it, remove it from its block, drop its operand
    /// uses from the def-use index, and tombstone its result values. Erasing a
    /// block's terminator clears the block's terminator, removes its outgoing
    /// edges from the predecessor mirror, and leaves the block unterminated
    /// (see [`InsertionPoint::Terminator`](crate::InsertionPoint::Terminator)).
    /// Statement-owned blocks, `CFG`s, `DiGraph`s, and `UnGraph`s nested inside
    /// `stmt` are tombstoned with it, recursively.
    ///
    /// A graph member is erased the same way, except that instead of leaving a
    /// block chain it leaves its graph: a `DiGraph` member or `UnGraph` node
    /// loses its node and the edges touching it, and an `UnGraph` edge
    /// statement leaves the graph's member map.
    ///
    /// Rejects — leaving the stage untouched — if `stmt` is unknown, is owned
    /// by nothing, still has results that are used elsewhere (a `DiGraph`
    /// yield counts as a use, and so does a node reading an `UnGraph` edge
    /// statement's wire), or a surviving block branches to a block nested in
    /// it at any depth ([`RewriteError::BlockHasPredecessors`]; edges from
    /// the block of an erased terminator go away with it). Records
    /// [`MutationEvent::ErasedStatement`] for each statement nested in `stmt`
    /// and then for `stmt`, followed by
    /// [`MutationEvent::ChangedTerminator`] when `stmt` was a terminator,
    /// [`MutationEvent::ChangedDiGraphTopology`] when it was a `DiGraph`
    /// member, or [`MutationEvent::ChangedUnGraphTopology`] when it was an
    /// `UnGraph` member.
    pub fn erase_statement(&mut self, stmt: Statement) -> Result<(), RewriteError> {
        if let Some(item) = stmt.get_info(self.stage) {
            match item.parent {
                Some(StatementParent::DiGraph(graph)) => {
                    self.check_no_outside_predecessors_within(bodies_of(&item.definition), None)?;
                    return self.erase_digraph_member(stmt, graph);
                }
                Some(StatementParent::UnGraph(graph)) => {
                    self.check_no_outside_predecessors_within(bodies_of(&item.definition), None)?;
                    return self.erase_ungraph_member(stmt, graph);
                }
                _ => {}
            }
        }
        let (block, operands, results, successors, is_terminator) = {
            let item = self.live_statement(stmt)?;
            let block = match item.parent {
                Some(StatementParent::Block(block)) => block,
                _ => return Err(RewriteError::NotInBlockBody(stmt)),
            };
            (
                block,
                item.definition
                    .arguments()
                    .copied()
                    .collect::<Vec<SSAValue>>(),
                item.definition
                    .results()
                    .map(|r| SSAValue::from(*r))
                    .collect::<Vec<SSAValue>>(),
                item.definition
                    .successors()
                    .map(|successor| successor.target())
                    .collect::<HashSet<Block>>(),
                item.definition.is_terminator(),
            )
        };

        self.ensure_results_unused(stmt)?;
        // Erasing a terminator removes its block's outgoing edges, so edges
        // from that block into the nested bodies go away with it.
        self.check_no_outside_predecessors_within(
            bodies_of(&stmt.expect_info(self.stage).definition),
            is_terminator.then_some(block),
        )?;

        if is_terminator {
            // The terminator is not in the chain; clear the block's pointer.
            if let Some(block_info) = block.get_info_mut(self.stage) {
                block_info.terminator = None;
            }
            // Only terminators carry successors, so the block's outgoing edges
            // are exactly this statement's; each target loses its entry.
            for target in successors {
                remove_predecessor(self.stage, target, block);
            }
        } else {
            self.unlink(stmt, block);
        }

        // Drop the def-use edges this statement contributed, erase the bodies
        // nested in it, then tombstone its (now unused) result values and the
        // statement itself.
        for (index, operand) in operands.into_iter().enumerate() {
            remove_use(self.stage, operand, Use::StatementOperand { stmt, index });
        }
        self.tombstone_nested_bodies(stmt);
        for result in results {
            let _ = self.stage.ssas.delete(result);
        }
        let _ = self.stage.statement_arena_mut().delete(stmt);

        self.events.push(MutationEvent::ErasedStatement {
            stmt,
            parent: Some(StatementParent::Block(block)),
        });
        if is_terminator {
            self.events.push(MutationEvent::ChangedTerminator { block });
        }
        Ok(())
    }

    /// [`RewriteError::StatementResultsInUse`] if a result of the live `stmt`
    /// is still used.
    pub(super) fn ensure_results_unused(&self, stmt: Statement) -> Result<(), RewriteError> {
        let used = stmt
            .expect_info(self.stage)
            .definition
            .results()
            .any(|&result| {
                SSAValue::from(result)
                    .get_info(self.stage)
                    .is_some_and(|info| !info.uses().is_empty())
            });
        if used {
            Err(RewriteError::StatementResultsInUse(stmt))
        } else {
            Ok(())
        }
    }

    /// Tombstone `block`, its arguments, and every statement it holds, the
    /// terminator included, recursing into nested bodies.
    ///
    /// Mirrors [`Rewriter::erase_statement`] per statement, minus its checks
    /// and chain relinking: the caller guarantees no value defined in `block`
    /// is used outside it, and the whole chain dies at once. Each statement's
    /// uses and outgoing edges are dropped, so the use and predecessor mirrors
    /// stay exact. Block-list links are left to the caller.
    pub(super) fn tombstone_block(&mut self, block: Block) {
        let Some(info) = block.get_info(self.stage) else {
            return;
        };
        let args: SmallVec<[SSAValue; 4]> = info.arguments.iter().map(|&a| a.into()).collect();
        let terminator = info.terminator;

        // Read `next` before tombstoning: a tombstoned statement's `get_info`
        // returns `None`, so its links can't be followed afterwards.
        let mut current = info.statements.head;
        while let Some(stmt) = current {
            current = stmt.get_info(self.stage).and_then(|item| item.node.next);
            self.tombstone_statement(stmt, Some(block));
        }
        if let Some(stmt) = terminator {
            self.tombstone_statement(stmt, Some(block));
        }

        for arg in args {
            let _ = self.stage.ssas.delete(arg);
        }
        let _ = self.stage.nodes.blocks.delete(block);
    }

    /// The per-statement step of [`Rewriter::tombstone_block`] and graph
    /// tombstoning: drop `stmt`'s uses and, for a block member, its outgoing
    /// edges from `block`; erase its nested bodies; then tombstone its results
    /// and itself, and record [`MutationEvent::ErasedStatement`].
    pub(super) fn tombstone_statement(&mut self, stmt: Statement, block: Option<Block>) {
        let (parent, operands, results, successors) = {
            let item = stmt.expect_info(self.stage);
            let definition = &item.definition;
            (
                item.parent,
                definition
                    .arguments()
                    .copied()
                    .collect::<SmallVec<[SSAValue; 4]>>(),
                definition
                    .results()
                    .map(|r| SSAValue::from(*r))
                    .collect::<SmallVec<[SSAValue; 2]>>(),
                definition
                    .successors()
                    .map(|s| s.target())
                    .collect::<SmallVec<[Block; 2]>>(),
            )
        };
        for (index, operand) in operands.into_iter().enumerate() {
            remove_use(self.stage, operand, Use::StatementOperand { stmt, index });
        }
        if let Some(block) = block {
            for target in successors {
                remove_predecessor(self.stage, target, block);
            }
        }
        self.tombstone_nested_bodies(stmt);
        for result in results {
            let _ = self.stage.ssas.delete(result);
        }
        let _ = self.stage.statement_arena_mut().delete(stmt);
        self.events
            .push(MutationEvent::ErasedStatement { stmt, parent });
    }

    /// Tombstone the statement-owned blocks, `CFG`s, `DiGraph`s, and `UnGraph`s
    /// nested in `stmt`.
    fn tombstone_nested_bodies(&mut self, stmt: Statement) {
        for body in bodies_of(&stmt.expect_info(self.stage).definition) {
            self.tombstone_body(body);
        }
    }

    /// Where a statement goes when placed on `side` of `anchor`: its block,
    /// and the chain statements that will sit directly before and after it
    /// (`None` at either end of the chain).
    ///
    /// The terminator sits outside the chain, so a place before it is the end
    /// of the chain, and nothing can follow it ([`RewriteError::AnchorIsTerminator`]).
    /// Rejects an unknown `anchor` or one not in a block body.
    pub(super) fn slot_at(
        &self,
        anchor: Statement,
        side: Side,
    ) -> Result<(Block, Option<Statement>, Option<Statement>), RewriteError> {
        let item = self.live_statement(anchor)?;
        let block = match item.parent {
            Some(StatementParent::Block(block)) => block,
            _ => return Err(RewriteError::NotInBlockBody(anchor)),
        };
        let (prev, next) = match (item.definition.is_terminator(), side) {
            (true, Side::After) => return Err(RewriteError::AnchorIsTerminator(anchor)),
            (true, Side::Before) => {
                let tail = block
                    .get_info(self.stage)
                    .and_then(|b| b.statements.tail().copied());
                // The tail ends the chain, so the statement becomes the tail.
                debug_assert!(tail.is_none_or(|t| t.next(self.stage).is_none()));
                (tail, None)
            }
            (false, Side::After) => (Some(anchor), item.node.next),
            (false, Side::Before) => (item.node.prev, Some(anchor)),
        };
        Ok((block, prev, next))
    }

    /// Swap `stmt`'s definition for `definition` in place, keeping the same
    /// statement id, position (block slot, graph node, or `UnGraph` edge
    /// statement), and result values.
    ///
    /// The replacement must declare the same number of results and the same
    /// terminator-ness as the original, so result SSA values and the block's
    /// terminator cache stay valid; the original result ids are preserved
    /// regardless of what `definition` carries in its result slots.
    ///
    /// Every derived mirror stays current. Operand uses are updated to match
    /// the new operands, and `BlockInfo::predecessors` is updated for any
    /// control-flow edge the replacement adds or drops. The block-body and CFG
    /// chain mirrors need no update: the statement keeps its id, chain links,
    /// and terminator-ness.
    ///
    /// The bodies (blocks, `CFG`s, `DiGraph`s, `UnGraph`s) the definition
    /// names may change. Bodies named by both definitions are untouched, so
    /// reordering them (swapping an `if`'s arms) just works. A body only the
    /// old definition named is tombstoned with everything nested in it, as
    /// erasing the statement would do. A body only the new one names gets
    /// `stmt` as its parent; it must be live, owned by nothing, created by this
    /// `Rewriter`, and not enclose `stmt`. For a `DiGraph` member, the
    /// edges into it follow the operand values it gains or loses; for an
    /// `UnGraph` node, the wires it leaves and joins are resynced. An `UnGraph`
    /// edge statement keeps its result ids, so its wires and their edges are
    /// unchanged.
    ///
    /// Rejects (leaving the stage untouched) if `stmt` is unknown or owned by
    /// nothing, is a module member, changes result arity or terminator-ness, gives a
    /// non-terminator successors, names an operand or successor target that
    /// is not live, or — for an `UnGraph` member — changes whether it is an
    /// edge statement ([`RewriteError::EdgeRoleMismatch`]) or gives an edge
    /// statement operands, or names a body that is not live
    /// ([`RewriteError::UnknownBody`]), belongs to something else
    /// ([`RewriteError::BodyOwnedElsewhere`]), was not created by this
    /// `Rewriter` ([`RewriteError::BodyNotDetached`]), is named twice
    /// ([`RewriteError::BodyListedTwice`]), or encloses `stmt`
    /// ([`RewriteError::BodyEnclosesOwner`]). It also rejects if a surviving
    /// block branches to a block nested at any depth in a body it drops, or a
    /// new successor targets one ([`RewriteError::BlockHasPredecessors`]); a
    /// replaced terminator's old edges go away with it.
    ///
    /// Records [`MutationEvent::ErasedStatement`] for each statement in a
    /// dropped body, then [`MutationEvent::ReplacedStatement`], then
    /// [`MutationEvent::ChangedBodyNesting`] if the bodies changed, followed by
    /// [`MutationEvent::ChangedTerminator`] when `stmt` is a terminator, or by
    /// [`MutationEvent::ChangedDiGraphTopology`] /
    /// [`MutationEvent::ChangedUnGraphTopology`] when it is a graph member whose
    /// edges changed. If `definition`, with `stmt`'s result ids in its result
    /// slots, equals `stmt`'s definition, nothing changes and no event is
    /// recorded.
    pub fn replace_statement(
        &mut self,
        stmt: Statement,
        definition: L,
    ) -> Result<(), RewriteError> {
        self.replace_with_fewer_results(stmt, definition, &[])
    }

    /// Like [`Rewriter::replace_statement`], but `definition` drops the
    /// results of `stmt` at the indices in `dropped`.
    ///
    /// `definition` has one result per kept result. The kept results keep
    /// their SSA values and order, and are renumbered; the dropped ones are
    /// tombstoned. Each dropped result must have no uses, and `definition`
    /// must not read it.
    ///
    /// Rejects, leaving the stage untouched, for the reasons
    /// [`Rewriter::replace_statement`] does, if `dropped` is not empty and
    /// `stmt` is an `UnGraph` member, whose results are wires
    /// ([`RewriteError::NotInBlockBody`]), or if an index in `dropped` is out
    /// of range ([`RewriteError::ResultIndexOutOfRange`]) or its result is
    /// still used or read by `definition` ([`RewriteError::ResultInUse`]).
    ///
    /// Records the events [`Rewriter::replace_statement`] does.
    pub fn replace_with_fewer_results(
        &mut self,
        stmt: Statement,
        definition: L,
        dropped: &[usize],
    ) -> Result<(), RewriteError> {
        let prepared = self.prepare_replacement(stmt, &definition, dropped)?;
        self.commit_replacement(stmt, prepared, definition);
        Ok(())
    }

    /// Check [`Rewriter::replace_with_fewer_results`]'s preconditions without
    /// mutating, capturing the old state the commit step needs.
    pub(super) fn prepare_replacement(
        &self,
        stmt: Statement,
        definition: &L,
        dropped: &[usize],
    ) -> Result<PreparedReplacement, RewriteError> {
        let (
            old_operands,
            old_results,
            old_successors,
            parent,
            old_is_terminator,
            old_is_edge,
            old_bodies,
        ) = {
            let item = self.live_statement(stmt)?;
            let Some(parent) = item.parent else {
                return Err(RewriteError::NotInBlockBody(stmt));
            };
            // A module member may be a specialization's definition. Keep it
            // intact until replacement can check the records that point at it.
            if matches!(parent, StatementParent::Module(_)) {
                return Err(RewriteError::NotInBlockBody(stmt));
            }
            (
                item.definition
                    .arguments()
                    .copied()
                    .collect::<Vec<SSAValue>>(),
                item.definition.results().copied().collect::<Vec<_>>(),
                item.definition
                    .successors()
                    .map(|successor| successor.target())
                    .collect::<HashSet<Block>>(),
                parent,
                item.definition.is_terminator(),
                item.definition.is_edge(),
                bodies_of(&item.definition),
            )
        };

        // An `UnGraph` edge statement's result is a wire, so an `UnGraph`
        // member's results are graph structure, not values to drop. A
        // `DiGraph` member's are not: a yield is a use, which the check
        // below rejects, and an edge is keyed by its value, which a kept
        // result keeps.
        if !dropped.is_empty() && matches!(parent, StatementParent::UnGraph(_)) {
            return Err(RewriteError::NotInBlockBody(stmt));
        }
        for &index in dropped {
            let Some(&result) = old_results.get(index) else {
                return Err(RewriteError::ResultIndexOutOfRange { stmt, index });
            };
            let result = SSAValue::from(result);
            let used = result
                .get_info(self.stage)
                .is_some_and(|info| !info.uses().is_empty());
            // The replacement's operands are not uses yet, so check them too.
            let read_by_replacement = definition.arguments().any(|&arg| arg == result);
            if used || read_by_replacement {
                return Err(RewriteError::ResultInUse { stmt, index });
            }
        }
        let (dropped_results, kept_results): (Vec<_>, Vec<_>) = old_results
            .into_iter()
            .enumerate()
            .partition(|(index, _)| dropped.contains(index));
        let new_results = definition.results().count();
        if new_results != kept_results.len() {
            return Err(RewriteError::ResultArityMismatch {
                stmt,
                expected: kept_results.len(),
                found: new_results,
            });
        }
        if definition.is_terminator() != old_is_terminator {
            return Err(RewriteError::TerminatorKindMismatch(stmt));
        }
        // An UnGraph member keeps its role; an edge statement stays operand-free.
        if let StatementParent::UnGraph(_) = parent {
            if definition.is_edge() != old_is_edge {
                return Err(RewriteError::EdgeRoleMismatch(stmt));
            }
            if old_is_edge && definition.arguments().next().is_some() {
                return Err(RewriteError::EdgeStatementWithOperands);
            }
        }
        if !old_is_terminator && definition.successors().next().is_some() {
            return Err(RewriteError::NonTerminatorWithSuccessors);
        }
        for &operand in definition.arguments() {
            if operand.get_info(self.stage).is_none() {
                return Err(RewriteError::UnknownValue(operand));
            }
        }
        for successor in definition.successors() {
            let target = successor.target();
            self.live_block(target)?;
        }
        // Bodies kept from the old definition stay as they are; a body the
        // new one gains must be free for `stmt` to own.
        let new_bodies = bodies_of(definition);
        self.check_new_bodies(&new_bodies, &old_bodies, parent)?;
        let dropped_bodies: SmallVec<[Body; 2]> = old_bodies
            .iter()
            .copied()
            .filter(|body| !new_bodies.contains(body))
            .collect();
        // The dropped bodies are tombstoned, so no surviving block may branch
        // into them. A terminator's old edges are replaced by its new ones, so
        // its block's old edges into them are fine, but no new one may target
        // a block they delete.
        let except_edges_from = match parent {
            StatementParent::Block(block) if old_is_terminator => Some(block),
            _ => None,
        };
        let to_be_deleted = self.check_no_outside_predecessors_within(
            dropped_bodies.iter().copied(),
            except_edges_from,
        )?;
        if let Some(block) = except_edges_from {
            for successor in definition.successors() {
                let target = successor.target();
                if to_be_deleted.contains(&target) {
                    return Err(RewriteError::BlockHasPredecessors {
                        block: target,
                        pred: block,
                    });
                }
            }
        }
        let gained_bodies = new_bodies
            .into_iter()
            .filter(|body| !old_bodies.contains(body))
            .collect();

        Ok(PreparedReplacement {
            old_operands,
            kept_results: kept_results.into_iter().map(|(_, result)| result).collect(),
            dropped_results: dropped_results
                .into_iter()
                .map(|(_, result)| result)
                .collect(),
            old_successors,
            parent,
            is_terminator: old_is_terminator,
            dropped_bodies,
            gained_bodies,
        })
    }

    /// Install a definition already checked by
    /// [`Rewriter::prepare_replacement`], keeping every derived mirror current
    /// (see [`Rewriter::replace_statement`]).
    pub(super) fn commit_replacement(
        &mut self,
        stmt: Statement,
        prepared: PreparedReplacement,
        definition: L,
    ) {
        let PreparedReplacement {
            old_operands,
            kept_results,
            dropped_results,
            old_successors,
            parent,
            is_terminator,
            dropped_bodies,
            gained_bodies,
        } = prepared;
        let new_operands: Vec<SSAValue> = definition.arguments().copied().collect();
        let new_successors: HashSet<Block> = definition
            .successors()
            .map(|successor| successor.target())
            .collect();

        // Preserve the original result ids in the incoming definition so its
        // results keep their SSA identity and types.
        let mut definition = definition;
        for (slot, &old) in definition.results_mut().zip(&kept_results) {
            *slot = old;
        }
        // Nothing to change: `definition` is the one `stmt` already has.
        if stmt.expect_info(self.stage).definition == definition {
            return;
        }

        // An UnGraph node's slots may leave some wires and join others.
        let wires = match parent {
            StatementParent::UnGraph(graph) => {
                self.snapshot_wires(graph, old_operands.iter().chain(&new_operands).copied())
            }
            _ => Default::default(),
        };

        // Update the def-use index: drop the old operand edges, install the new.
        for (index, &operand) in old_operands.iter().enumerate() {
            remove_use(self.stage, operand, Use::StatementOperand { stmt, index });
        }
        if let Some(item) = stmt.get_info_mut(self.stage) {
            item.definition = definition;
        }
        for (index, &operand) in new_operands.iter().enumerate() {
            add_use(self.stage, operand, Use::StatementOperand { stmt, index });
        }
        if !dropped_results.is_empty() {
            for result in dropped_results {
                let _ = self.stage.ssas.delete(SSAValue::from(result));
            }
            for (index, &result) in kept_results.iter().enumerate() {
                if let Some(info) = SSAValue::from(result).get_info_mut(self.stage) {
                    info.kind = SSAKind::Result(stmt, index);
                }
            }
        }

        // Keep the bodies' parents in step with the definition that names
        // them: drop what it no longer names, adopt what it newly does.
        let bodies_changed = !dropped_bodies.is_empty() || !gained_bodies.is_empty();
        for body in dropped_bodies {
            self.tombstone_body(body);
        }
        for body in gained_bodies {
            self.adopt_body(body, stmt);
        }

        let parent_block = match parent {
            StatementParent::Block(block) => block,
            StatementParent::DiGraph(graph) => {
                // A member has no block edges; its operand edges follow its
                // operands. Results keep their ids, so outgoing edges stand.
                // Edges depend only on the multiset of operand values, so
                // only the values gained or lost are touched.
                let mut dropped = old_operands;
                let mut gained = Vec::new();
                for operand in new_operands {
                    match dropped.iter().position(|&old| old == operand) {
                        Some(pos) => {
                            dropped.swap_remove(pos);
                        }
                        None => gained.push(operand),
                    }
                }
                let mut changed = false;
                for operand in dropped {
                    changed |= self.remove_operand_edge(graph, stmt, operand);
                }
                for operand in gained {
                    changed |= self.add_operand_edge(graph, stmt, operand);
                }
                self.push_replaced(stmt, bodies_changed);
                if changed {
                    self.events
                        .push(MutationEvent::ChangedDiGraphTopology { graph });
                }
                return;
            }
            StatementParent::UnGraph(graph) => {
                // Results keep their ids, so the wires an edge statement
                // defines and their readers are unchanged; a node's wires are
                // resynced. An edge statement has no operands, so its snapshot
                // is empty.
                self.push_replaced(stmt, bodies_changed);
                if self.resync_wires(graph, wires) {
                    self.events
                        .push(MutationEvent::ChangedUnGraphTopology { graph });
                }
                return;
            }
            StatementParent::Module(_) => {
                unreachable!("prepare_replacement rejects module members")
            }
        };

        // Update the predecessor mirror. Only terminators are expected to have successors.
        // Remove the parent_block from the predecessor list of any successor that is
        // also not a successor of the new definition. Similarly, only add parent_block
        // to the predecessor list of any successor that does not already have it.
        // For example, when making the replacement cond_branch(t, t) -> cond_branch(t, u)
        // there is still an edge from parent_block to t, so we don't update t's predecessors
        if is_terminator {
            for &target in old_successors.difference(&new_successors) {
                remove_predecessor(self.stage, target, parent_block);
            }
            for &target in new_successors.difference(&old_successors) {
                add_predecessor(self.stage, target, parent_block);
            }
        }

        self.push_replaced(stmt, bodies_changed);
        if is_terminator {
            self.events.push(MutationEvent::ChangedTerminator {
                block: parent_block,
            });
        }
    }
}

impl<L: Dialect> Rewriter<'_, L> {
    /// Record `stmt`'s replacement, and the change to its bodies if any.
    fn push_replaced(&mut self, stmt: Statement, bodies_changed: bool) {
        self.events.push(MutationEvent::ReplacedStatement { stmt });
        if bodies_changed {
            self.events
                .push(MutationEvent::ChangedBodyNesting { owner: stmt });
        }
    }
}

/// Which side of an anchor statement an edit places a statement on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Before,
    After,
}

/// Old-state snapshot taken by [`Rewriter::prepare_replacement`].
pub(super) struct PreparedReplacement {
    old_operands: Vec<SSAValue>,
    /// The results the new definition keeps, in order.
    kept_results: Vec<crate::ResultValue>,
    /// The results the new definition drops.
    dropped_results: Vec<crate::ResultValue>,
    /// Bodies the old definition named and the new one does not.
    dropped_bodies: SmallVec<[Body; 2]>,
    /// Bodies the new definition names and the old one did not.
    gained_bodies: SmallVec<[Body; 2]>,
    old_successors: HashSet<Block>,
    parent: StatementParent,
    is_terminator: bool,
}

/// Remove one occurrence of `site` from `value`'s use list, if present.
#[inline]
pub(super) fn remove_use<L: Dialect>(stage: &mut StageInfo<L>, value: SSAValue, site: Use) {
    match stage.ssas.get_mut(value).and_then(|item| item.as_mut()) {
        Some(info) => {
            stage
                .positions
                .remove(crate::Id::from(value).raw(), info.uses_mut(), site);
        }
        // Erasing a body deletes a result before its later readers; their
        // cached offsets must still go.
        None => stage.positions.forget(site),
    }
}

/// Record `site` on `value`'s use list.
#[inline]
pub(super) fn add_use<L: Dialect>(stage: &mut StageInfo<L>, value: SSAValue, site: Use) {
    if let Some(info) = stage.ssas.get_mut(value).and_then(|item| item.as_mut()) {
        stage
            .positions
            .push(crate::Id::from(value).raw(), info.uses_mut(), site);
    }
}

/// Remove one occurrence of `pred` from `block`'s predecessor list, if present.
///
/// One entry per `(source, target)` pair, so callers must only reach this for
/// a target that does not have any other edges from `block`
pub(super) fn remove_predecessor<L: Dialect>(stage: &mut StageInfo<L>, block: Block, pred: Block) {
    let Some(block_info) = block.get_info_mut(stage) else {
        return;
    };
    if let Some(pos) = block_info.predecessors.iter().position(|p| *p == pred) {
        block_info.predecessors.swap_remove(pos);
    }
}

/// Record `pred` on `block`'s predecessor list.
///
/// One entry per `(source, target)` pair, so callers must only reach this for
/// a target that did not already have an edge from `pred`.
pub(super) fn add_predecessor<L: Dialect>(stage: &mut StageInfo<L>, block: Block, pred: Block) {
    if let Some(info) = block.get_info_mut(stage) {
        info.predecessors.push(pred);
    }
}
