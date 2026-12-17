use std::fmt;
use std::ops::Deref;

use crate::builder::ssas::{BuilderSSAs, SSAMut, SSARef};
use crate::builder::ungraph::UnGraphRole;
use crate::derived::{Since, derive_mirrors, derive_partial, install_mirrors};
use crate::node::ssa::{BuilderSSAInfo, BuilderSSAKind, SSAKind, SSAValue};
use crate::node::stmt::StatementParent;
use crate::stage::arenas::Arenas;
use crate::{Dialect, Finding, Savepoint, StageInfo, node::*};

/// Trait for types that provide mutable access to a [`BuilderStageInfo`].
///
/// Only [`BuilderStageInfo`] implements this. The trait exists so that
/// derive-generated builder functions can use it as a bound and produce a
/// helpful compiler error when someone accidentally passes `&mut StageInfo`
/// instead of `&mut BuilderStageInfo`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a builder stage — cannot construct IR on finalized `StageInfo`",
    note = "use `stage.with_builder(|b| {{ ... }})` to get a `&mut BuilderStageInfo` for construction"
)]
pub trait AsBuildStage<L: Dialect> {
    /// Get a mutable reference to the underlying [`BuilderStageInfo`].
    fn as_build_stage(&mut self) -> &mut BuilderStageInfo<L>;
}

impl<L: Dialect> AsBuildStage<L> for BuilderStageInfo<L> {
    fn as_build_stage(&mut self) -> &mut BuilderStageInfo<L> {
        self
    }
}

/// Error returned by [`BuilderStageInfo::finalize`] when build-time SSAs
/// have not been resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinalizeError {
    /// A `BuilderSSAKind::Unresolved` SSA was found — the builder did not resolve
    /// all placeholder references.
    UnresolvedSSA(SSAValue),
    /// A `BuilderSSAKind::Test` SSA was found — test-only SSAs must not appear in
    /// finalized IR.
    TestSSA(SSAValue),
    /// An SSA value has no type set (`ty` is `None`).
    MissingType(SSAValue),
    /// The IR being finalized has dangling references. These are all reported as [`Finding`]s
    MalformedIR(Vec<Finding>),
}

impl fmt::Display for FinalizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FinalizeError::UnresolvedSSA(ssa) => {
                write!(f, "unresolved SSA value {ssa} in finalized IR")
            }
            FinalizeError::TestSSA(ssa) => {
                write!(f, "test SSA value {ssa} in finalized IR")
            }
            FinalizeError::MissingType(ssa) => {
                write!(f, "SSA value {ssa} has no type set in finalized IR")
            }
            FinalizeError::MalformedIR(findings) => {
                write!(f, "IR is malformed: ({} findings)", findings.len())?;
                for finding in findings {
                    write!(f, "\n  - {finding}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for FinalizeError {}

/// Builder for constructing IR within a single compilation stage.
///
/// `BuilderStageInfo` holds the same node arenas as [`StageInfo`] (blocks,
/// statements, cfgs, graphs, etc.). Its SSA values come in two tiers: those
/// of the stage it was made from keep their [`SSAInfo`](crate::SSAInfo), with a
/// type and a resolved kind, and those it creates are [`BuilderSSAInfo`], which
/// allow `Option<L::Type>` and [`BuilderSSAKind`] placeholders during
/// construction. Read them with [`ssa_info`](Self::ssa_info).
///
/// # Lifecycle
///
/// 1. Create: `BuilderStageInfo::default()` or `BuilderStageInfo::from(stage_info)`
/// 2. Build: use builder methods to construct IR nodes
/// 3. Finalize: call [`finalize()`](Self::finalize) to validate and convert to [`StageInfo`]
///
/// # Building blocks
///
/// Statements and SSA values:
/// ```ignore
/// let mut stage = BuilderStageInfo::<MyDialect>::default();
///
/// // Create a statement (the dialect enum value is the "definition")
/// let stmt = stage.statement().definition(MyDialect::Nop).new();
///
/// // Create a typed SSA value
/// let ssa = stage.ssa().name("x").ty(MyType::I32).kind(BuilderSSAKind::Result(stmt, 0)).new();
/// ```
///
/// Blocks with arguments and placeholder substitution:
/// ```ignore
/// // Placeholders reference block arguments by index — resolved when the block is built
/// let arg0 = stage.block_argument().index(0);
/// let arg1 = stage.block_argument().index(1);
///
/// let add = stage.statement().definition(MyDialect::Add(arg0, arg1)).new();
/// let ret = stage.statement().definition(MyDialect::Return).new();
///
/// let block = stage
///     .block()
///     .argument(MyType::I32).arg_name("x")
///     .argument(MyType::I64).arg_name("y")
///     .stmt(add)
///     .terminator(ret)
///     .new();
/// ```
///
/// CFG (containers of blocks):
/// ```ignore
/// let entry = stage.block().new();
/// let exit = stage.block().new();
/// let cfg = stage.cfg().add_block(entry).add_block(exit).new();
/// ```
///
/// # Finalization
///
/// [`finalize()`](Self::finalize) validates that every SSA value the builder
/// created has a type and a resolved kind, then converts them from
/// [`BuilderSSAInfo`] to [`SSAInfo`](crate::node::ssa::SSAInfo):
///
/// ```ignore
/// let finalized: StageInfo<MyDialect> = stage.finalize().unwrap();
///
/// // SSAInfo on finalized StageInfo has non-optional type and clean kind:
/// let ssa_info = some_ssa.expect_info(&finalized);
/// let ty: &MyType = ssa_info.ty();       // not Option
/// let kind: &SSAKind = ssa_info.kind();  // not BuilderSSAKind
/// ```
pub struct BuilderStageInfo<L: Dialect> {
    pub(crate) nodes: Arenas<L>,
    pub(crate) ssas: BuilderSSAs<L>,
}

impl<L: Dialect> Default for BuilderStageInfo<L> {
    fn default() -> Self {
        Self {
            nodes: Arenas::default(),
            ssas: BuilderSSAs::default(),
        }
    }
}

impl<L: Dialect> fmt::Debug for BuilderStageInfo<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BuilderStageInfo")
            .field("name", &self.nodes.name)
            .field("stage_id", &self.nodes.stage_id)
            .finish_non_exhaustive()
    }
}

impl<L: Dialect> From<StageInfo<L>> for BuilderStageInfo<L> {
    /// Borrow the stage's arenas unchanged: its SSA values stay typed, and
    /// the builder's new ones are numbered after them.
    fn from(stage: StageInfo<L>) -> Self {
        Self {
            nodes: stage.nodes,
            ssas: BuilderSSAs::from(stage.ssas),
        }
    }
}

impl<L: Dialect> Deref for BuilderStageInfo<L> {
    type Target = Arenas<L>;

    fn deref(&self) -> &Self::Target {
        &self.nodes
    }
}

// ---- SSA-specific accessor methods ----

impl<L: Dialect> BuilderStageInfo<L> {
    /// An SSA value, whether the stage already had it or the builder
    /// created it. `None` if it is deleted or unknown.
    pub fn ssa_info(&self, ssa: impl Into<SSAValue>) -> Option<SSARef<'_, L>> {
        self.ssas.get(ssa.into())
    }

    /// Mutable access to an SSA value. One the stage already had only takes
    /// a type and a resolved kind.
    pub fn ssa_mut(&mut self, ssa: impl Into<SSAValue>) -> Option<SSAMut<'_, L>> {
        self.ssas.get_mut(ssa.into())
    }

    /// An SSA value this builder created, which alone may hold a
    /// placeholder kind or lack a type. `None` for any other value.
    pub fn new_ssa_mut(&mut self, ssa: impl Into<SSAValue>) -> Option<&mut BuilderSSAInfo<L>> {
        self.ssas.new_mut(ssa.into())
    }

    /// The id the next SSA value created will get, for a definition that
    /// names its result before the value exists.
    pub fn next_ssa_id(&self) -> SSAValue {
        self.ssas.next_id()
    }

    /// Every live SSA value, the stage's own first.
    pub fn ssa_infos(&self) -> impl Iterator<Item = SSARef<'_, L>> {
        self.ssas.iter()
    }
}

// ---- Finalization ----

impl<L: Dialect> BuilderStageInfo<L> {
    /// Validate the IR and return a [`StageInfo`].
    ///
    /// Checks that no SSA value the builder created is `BuilderSSAKind::Unresolved`
    /// or `BuilderSSAKind::Test` or lacks a type, converts them to
    /// [`SSAInfo`](crate::node::ssa::SSAInfo), and derives the metadata of the
    /// whole stage, reporting malformed IR.
    pub fn finalize(self) -> Result<StageInfo<L>, FinalizeError> {
        self.ssas.check()?;
        let mut stage = StageInfo {
            nodes: self.nodes,
            ssas: self.ssas.into_finished(),
        };
        // A savepoint left open has nothing left to return to.
        stage.commit_frames();
        let mirrors = derive_mirrors(&stage)
            .map_err(|e| FinalizeError::MalformedIR(e.findings().to_vec()))?;
        install_mirrors(&mut stage, mirrors);
        Ok(stage)
    }

    /// End a [`StageInfo::with_builder`] session: put the IR back in
    /// `stage`, and either keep and check it or undo the session.
    ///
    /// If `keep` is false, or the check fails, the session is rolled back:
    /// the stage is exactly as it was when the session began, sealed as it
    /// was, at the cost of what the session did. The check reports the first
    /// SSA value the builder created that may not be finalized, and otherwise
    /// every [`Finding`] about the derived IR (an operand, yield, successor,
    /// parent or value owner naming something that is not live) as
    /// [`FinalizeError::MalformedIR`]. Only what the builder created is
    /// checked, converted, and, unless something older changed, derived; see
    /// [`Since::incremental`].
    ///
    /// Deriving runs dialect code, which may panic. The session is then
    /// rolled back into `stage` before the panic resumes, so the stage is
    /// never lost.
    pub(crate) fn finish_session(
        self,
        session: &Savepoint,
        keep: bool,
        stage: &mut StageInfo<L>,
    ) -> Result<(), FinalizeError> {
        let checked = if keep { self.ssas.check() } else { Ok(()) };
        *stage = StageInfo {
            nodes: self.nodes,
            ssas: self.ssas.into_finished(),
        };
        if !keep {
            stage.rollback_session(session);
            return Ok(());
        }
        let derived = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            checked.and_then(|()| {
                let (mirrors, findings) = derive_partial(stage, Since::incremental(stage));
                match findings.is_empty() {
                    true => Ok(mirrors),
                    false => Err(FinalizeError::MalformedIR(findings)),
                }
            })
        }));
        match derived {
            Ok(Ok(mirrors)) => {
                // Installing writes older items; nothing is left to undo.
                stage.commit_session(session);
                install_mirrors(stage, mirrors);
                Ok(())
            }
            Ok(Err(error)) => {
                stage.rollback_session(session);
                Err(error)
            }
            Err(payload) => {
                stage.rollback_session(session);
                std::panic::resume_unwind(payload)
            }
        }
    }
}

// ---- Builder methods (create/mutate nodes) ----

impl<L: Dialect> BuilderStageInfo<L> {
    /// Attach statements and an optional terminator to an existing block.
    pub fn attach_statements_to_block(
        &mut self,
        block: Block,
        stmts: &[Statement],
        terminator: Option<Statement>,
    ) {
        for &stmt in stmts {
            self.nodes.statements[stmt].parent = Some(StatementParent::Block(block));
        }
        if let Some(term) = terminator {
            self.nodes.statements[term].parent = Some(StatementParent::Block(block));
        }
        let linked = self.link_statements(stmts);
        let block_info = &mut self.nodes.blocks[block];
        block_info.statements = linked;
        block_info.terminator = terminator;
    }

    /// Move `real` block payload into `stub`, preserving external block IDs.
    pub fn remap_block_identity(&mut self, stub: Block, real: Block) {
        let mut real_info: BlockInfo<L> = (*self.blocks[real]).clone();

        // Collect statements by walking the linked list directly
        let mut statements = Vec::new();
        let mut current = real_info.statements.head().copied();
        while let Some(stmt) = current {
            statements.push(stmt);
            current = self.statements[stmt].node.next;
        }
        let terminator = real_info.terminator;

        for stmt in statements {
            self.nodes.statements[stmt].parent = Some(StatementParent::Block(stub));
        }
        if let Some(term) = terminator {
            self.nodes.statements[term].parent = Some(StatementParent::Block(stub));
        }

        for (idx, arg) in real_info.arguments.iter().copied().enumerate() {
            let mut arg_info = self
                .ssas
                .get_mut(arg.into())
                .expect("block argument SSA not found in builder stage");
            let kind = arg_info.as_ref().builder_kind();
            if let BuilderSSAKind::BlockArgument(owner, _) = kind {
                debug_assert_eq!(
                    owner, real,
                    "unexpected block-arg owner while remapping block identity"
                );
                arg_info.set_kind(SSAKind::BlockArgument(stub, idx));
            }
        }

        real_info.node.ptr = stub;
        *self.nodes.blocks[stub] = real_info;
        let _ = self.nodes.blocks.delete(real);
    }

    /// Attach node statements and yield values to an existing digraph.
    pub fn attach_nodes_to_digraph(
        &mut self,
        dg: DiGraph,
        nodes: &[Statement],
        yields: &[SSAValue],
    ) {
        for &stmt_id in nodes {
            let info = &self.statements[stmt_id];
            assert!(
                !info.definition.is_terminator(),
                "Cannot add terminator statement {:?} as a digraph node",
                info.definition
            );
            assert!(
                info.definition.successors().next().is_none(),
                "Cannot add statement {:?} with successors as a digraph node",
                info.definition
            );
        }

        self.nodes.digraphs[dg].extra.yields = yields.to_vec();
        self.add_graph_members(StatementParent::DiGraph(dg), nodes);
    }

    /// Make `stmts` members of the graph `parent` names. Membership only: the
    /// member map and petgraph are derived from parents and operands when the
    /// stage is finalized, which also reports a wire read by more than two
    /// node slots.
    pub(crate) fn add_graph_members(&mut self, parent: StatementParent, stmts: &[Statement]) {
        for &stmt_id in stmts {
            let info = &mut self.nodes.statements[stmt_id];
            assert!(
                info.parent.is_none() || info.parent == Some(parent),
                "Statement `{stmt_id:?}` already has a different parent"
            );
            info.parent = Some(parent);
        }
    }

    /// Assert `stmt` may be an `UnGraph` member in `role`: an edge statement
    /// with no operands, or a node; never a terminator or a statement with
    /// successors.
    pub(crate) fn assert_ungraph_member(&self, stmt: Statement, role: UnGraphRole) {
        let definition = &self.statements[stmt].definition;
        match role {
            UnGraphRole::Edge => assert!(
                definition.is_edge(),
                "Cannot add non-edge statement {definition:?} as an ungraph edge"
            ),
            UnGraphRole::Node => assert!(
                !definition.is_edge(),
                "Cannot add edge statement {definition:?} as an ungraph node"
            ),
        }
        assert!(
            !definition.is_terminator(),
            "Cannot add terminator statement {definition:?} to an ungraph"
        );
        assert!(
            definition.successors().next().is_none(),
            "Cannot add statement {definition:?} with successors to an ungraph"
        );
        if role == UnGraphRole::Edge {
            assert!(
                definition.arguments().next().is_none(),
                "Cannot add edge statement {definition:?} with operands to an ungraph"
            );
        }
    }

    /// Attach edge and node statements to an existing ungraph.
    pub fn attach_nodes_to_ungraph(
        &mut self,
        ug: UnGraph,
        edge_stmts: &[Statement],
        node_stmts: &[Statement],
    ) {
        for &stmt in edge_stmts {
            self.assert_ungraph_member(stmt, UnGraphRole::Edge);
        }
        for &stmt in node_stmts {
            self.assert_ungraph_member(stmt, UnGraphRole::Node);
        }

        self.add_graph_members(StatementParent::UnGraph(ug), edge_stmts);
        self.add_graph_members(StatementParent::UnGraph(ug), node_stmts);
    }

    pub fn link_statements(&mut self, ptrs: &[Statement]) -> LinkedList<Statement> {
        for window in ptrs.windows(2) {
            let current = window[0];
            let next = window[1];
            let current_stmt = &mut self.nodes.statements[current];
            if let Some(next_node) = current_stmt.node.next {
                let info = &self.statements[next_node];
                panic!("Statement already has a next node: {:?}", info.definition);
            }
            current_stmt.node.next = Some(next);

            let next_stmt = &mut self.nodes.statements[next];
            if let Some(prev_node) = next_stmt.node.prev {
                let info = &self.statements[prev_node];
                panic!(
                    "Statement already has a previous node: {:?}",
                    info.definition
                );
            }
            next_stmt.node.prev = Some(current);
        }
        LinkedList {
            head: ptrs.first().copied(),
            tail: ptrs.last().copied(),
            len: ptrs.len(),
        }
    }

    pub fn link_blocks(&mut self, ptrs: &[Block]) -> LinkedList<Block> {
        for window in ptrs.windows(2) {
            let current = window[0];
            let next = window[1];
            let current_block = &mut self.nodes.blocks[current];
            if let Some(next_node) = current_block.node.next {
                let info = &self.blocks[next_node];
                panic!("Block already has a next node: {:?}", info);
            }
            current_block.node.next = Some(next);

            let next_block = &mut self.nodes.blocks[next];
            if let Some(prev_node) = next_block.node.prev {
                let info = &self.blocks[prev_node];
                panic!("Block already has a previous node: {:?}", info);
            }
            next_block.node.prev = Some(current);
        }
        LinkedList {
            head: ptrs.first().copied(),
            tail: ptrs.last().copied(),
            len: ptrs.len(),
        }
    }
}
