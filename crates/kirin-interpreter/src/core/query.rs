//! Engine-internal IR queries over stage enums.
//!
//! Engines need a handful of language-independent facts (block parameters,
//! statement order, CFG entry, function specialization) from typed
//! `StageInfo<L>` values. Each query is a [`StageAction`] dispatched through
//! kirin-ir's `StageDispatch` machinery; [`StageQuery`] bundles them into one
//! bound that any well-formed stage enum satisfies automatically.

use crate::Body;
use crate::InterpreterError;
use kirin_ir::{
    Block, BlockParent, CFG, CompileStage, Dialect, GetInfo, HasArguments, HasBlocks, HasCFG,
    HasCallableBody, HasDigraphs, HasStageInfo, HasUngraphs, PortParent, Program, SSAKind,
    SSAValue, SpecializedFunction, StageAction, StageInfo, StageMeta, StagedFunction, Statement,
    StatementParent, SupportsStageDispatch, Symbol, UniqueLiveSpecializationError, Use,
};
use smallvec::{SmallVec, smallvec};

/// Operands yielded by a structured body's terminator.
///
/// Most structured operations yield zero, one, or two values. Wider products
/// remain supported by spilling to the heap.
pub type TerminatorArgs = SmallVec<[SSAValue; 2]>;

/// Statements that can translate demand on a block argument.
///
/// Capacity matches [`kirin_ir::BlockInfo`]'s inline predecessor capacity.
pub(crate) type BlockArgumentPredecessorStatements = SmallVec<[Statement; 4]>;

/// Block parameters as SSA values.
pub struct BlockParams(pub Block);

impl<S, L> StageAction<S, L> for BlockParams
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = Vec<SSAValue>;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        let block = self
            .0
            .get_info(info)
            .ok_or(InterpreterError::MissingBlock(self.0))?;
        Ok(block
            .arguments()
            .iter()
            .copied()
            .map(SSAValue::from)
            .collect())
    }
}

/// First statement of a block (head of the statement list, or the cached
/// terminator for terminator-only blocks).
pub struct FirstStatement(pub Block);

impl<S, L> StageAction<S, L> for FirstStatement
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = Option<Statement>;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        Ok(self.0.first_statement(info))
    }
}

/// Statement after `after` within `block`, ending with the terminator.
pub struct NextStatement {
    pub block: Block,
    pub after: Statement,
}

impl<S, L> StageAction<S, L> for NextStatement
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = Option<Statement>;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        Ok(self.block.next_statement(info, self.after))
    }
}

/// Last statement of a block (the cached terminator when present, otherwise
/// the tail of the statement list).
pub struct LastStatement(pub Block);

impl<S, L> StageAction<S, L> for LastStatement
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = Option<Statement>;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        self.0
            .get_info(info)
            .ok_or(InterpreterError::MissingBlock(self.0))?;
        Ok(self.0.last_statement(info))
    }
}

/// Statement before `before` within `block`, stepping from the terminator
/// back onto the statement list.
pub struct PreviousStatement {
    pub block: Block,
    pub before: Statement,
}

impl<S, L> StageAction<S, L> for PreviousStatement
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = Option<Statement>;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        self.block
            .get_info(info)
            .ok_or(InterpreterError::MissingBlock(self.block))?;
        Ok(self.block.previous_statement(info, self.before))
    }
}

/// Entry block of a CFG.
pub struct CFGEntry(pub CFG);

impl<S, L> StageAction<S, L> for CFGEntry
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = Option<Block>;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        Ok(self.0.blocks(info).next())
    }
}

/// A digraph's inputs and outputs in boundary order. Sparse backward
/// propagation needs no execution schedule or topological sort.
pub enum DiGraphBoundary {
    Ports(kirin_ir::DiGraph),
    Yields(kirin_ir::DiGraph),
}

impl<S, L> StageAction<S, L> for DiGraphBoundary
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = Vec<SSAValue>;
    type Error = InterpreterError;

    fn run(
        &mut self,
        stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        let graph = match *self {
            Self::Ports(graph) | Self::Yields(graph) => graph,
        };
        let graph = graph
            .get_info(info)
            .ok_or(InterpreterError::MissingDiGraph { stage, graph })?;
        Ok(match self {
            Self::Ports(_) => graph.ports().iter().copied().map(SSAValue::from).collect(),
            Self::Yields(_) => graph.yields().to_vec(),
        })
    }
}

/// Everything the default digraph walker needs: the boundary ports, the
/// node statements in topological order, and the graph's yields.
#[derive(Clone, Debug)]
pub struct GraphWalkPlan {
    pub ports: Vec<kirin_ir::Port>,
    pub schedule: Vec<Statement>,
    pub yields: Vec<SSAValue>,
}

/// The walk plan of a digraph body (ports, toposorted nodes, yields).
///
/// Fails with [`InterpreterError::GraphHasCycle`] on cyclic digraphs: they
/// are structurally legal IR but have no single-pass execution order.
/// A graph absent from the queried stage yields [`InterpreterError::MissingDiGraph`].
pub struct DiGraphWalkQuery(pub kirin_ir::DiGraph);

impl<S, L> StageAction<S, L> for DiGraphWalkQuery
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = GraphWalkPlan;
    type Error = InterpreterError;

    fn run(
        &mut self,
        stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        let graph_info = self
            .0
            .get_info(info)
            .ok_or(InterpreterError::MissingDiGraph {
                stage,
                graph: self.0,
            })?;
        let order = petgraph::algo::toposort(graph_info.graph(), None)
            .map_err(|_| InterpreterError::GraphHasCycle(self.0))?;
        let schedule = order
            .into_iter()
            .map(|node| graph_info.graph()[node])
            .collect();
        Ok(GraphWalkPlan {
            ports: graph_info.ports().to_vec(),
            schedule,
            yields: graph_info.yields().to_vec(),
        })
    }
}

/// The unique live specialization of a staged function.
pub struct UniqueSpecialization(pub StagedFunction);

impl<S, L> StageAction<S, L> for UniqueSpecialization
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = Result<SpecializedFunction, InterpreterError>;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        let staged = self.0;
        let Some(staged_info) = staged.get_info(info) else {
            return Ok(Err(InterpreterError::MissingSpecialization(staged)));
        };
        Ok(match staged_info.unique_live_specialization() {
            Ok(function) => Ok(function),
            Err(UniqueLiveSpecializationError::NoSpecialization) => {
                Err(InterpreterError::MissingSpecialization(staged))
            }
            Err(UniqueLiveSpecializationError::Ambiguous { count }) => {
                Err(InterpreterError::AmbiguousSpecialization {
                    function: staged,
                    count,
                })
            }
        })
    }
}

/// Check that a specialization belongs to a candidate stage before linking it.
pub struct ValidateSpecialization(pub SpecializedFunction);

impl<S, L> StageAction<S, L> for ValidateSpecialization
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = ();
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        self.0
            .get_info(info)
            .map(|_| ())
            .ok_or(InterpreterError::MissingSpecializationRecord(self.0))
    }
}

/// Discover a specialization's callable body using only IR structure.
pub struct CallableBodyQuery(pub SpecializedFunction);

impl<S, L> StageAction<S, L> for CallableBodyQuery
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect + HasCallableBody,
{
    type Output = Body;
    type Error = InterpreterError;

    fn run(&mut self, _stage: CompileStage, info: &StageInfo<L>) -> Result<Body, InterpreterError> {
        let specialization = self
            .0
            .get_info(info)
            .ok_or(InterpreterError::MissingSpecializationRecord(self.0))?;
        let definition = *specialization.definition();
        definition
            .get_info(info)
            .ok_or(InterpreterError::MissingStatement(definition))?
            .definition()
            .callable_body()
            .ok_or(InterpreterError::NotCallable(definition))
    }
}

/// The kind (defining site) of an SSA value: statement result, block
/// argument, or graph port.
pub struct ValueKind(pub SSAValue);

impl<S, L> StageAction<S, L> for ValueKind
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = SSAKind;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        self.0
            .get_info(info)
            .map(|value| *value.kind())
            .ok_or(InterpreterError::MissingValue(self.0))
    }
}

/// The operands of `block`'s terminator (a structured body's yield slots).
/// Empty for a terminator-less block.
pub struct TerminatorArguments(pub Block);

impl<S, L> StageAction<S, L> for TerminatorArguments
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
    for<'a> L: HasArguments<'a>,
{
    type Output = TerminatorArgs;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        Ok(self
            .0
            .terminator(info)
            .map(|terminator| {
                terminator
                    .definition(info)
                    .arguments()
                    .copied()
                    .collect::<TerminatorArgs>()
            })
            .unwrap_or_default())
    }
}

/// Statements whose backward rules translate demand on a block argument.
///
/// A directly owned single-block body is translated by its structural owner.
/// A CFG block is translated by the terminator of each block in its finalized
/// predecessor index.
pub struct BlockArgumentPredecessors(pub Block);

impl<S, L> StageAction<S, L> for BlockArgumentPredecessors
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = BlockArgumentPredecessorStatements;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        let block = self
            .0
            .get_info(info)
            .ok_or(InterpreterError::MissingBlock(self.0))?;

        match block.parent() {
            Some(BlockParent::Statement(owner)) => Ok(smallvec![owner]),
            Some(BlockParent::CFG(_)) => block
                .predecessors()
                .iter()
                .map(|predecessor| {
                    predecessor.terminator(info).ok_or(InterpreterError::Custom(
                        "CFG predecessor block has no terminator",
                    ))
                })
                .collect(),
            None => Ok(SmallVec::new()),
        }
    }
}

/// The statement structurally owning a graph port's parent graph.
///
/// The port's [`PortParent`] identifies the authoritative graph, whose
/// `GraphInfo::parent` field identifies the statement whose dialect rule
/// translates values and demand across the graph boundary.
pub struct GraphPortOwner(pub PortParent);

impl<S, L> StageAction<S, L> for GraphPortOwner
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = Statement;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        let owner = match self.0 {
            PortParent::DiGraph(graph) => graph.get_info(info).and_then(|graph| graph.parent()),
            PortParent::UnGraph(graph) => graph.get_info(info).and_then(|graph| graph.parent()),
        };
        owner.ok_or(InterpreterError::Custom(
            "graph port has no owning statement",
        ))
    }
}

/// Ownership queries over values and return sites.
pub enum ValueUnits {
    /// The units enclosing the definition and each use, innermost first.
    Value(SSAValue),
    /// Reject a return that crosses a graph before reaching its walk's root.
    ReturnBoundary {
        statement: Statement,
        work_body: Body,
    },
}

/// Enclosing units of one site, innermost first.
pub type UnitChain = SmallVec<[Body; 2]>;

impl<S, L> StageAction<S, L> for ValueUnits
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = (UnitChain, Vec<UnitChain>);
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        let value = match *self {
            Self::Value(value) => value,
            Self::ReturnBoundary {
                statement,
                work_body,
            } => {
                validate_return_boundary(info, statement, work_body)?;
                return Ok((UnitChain::new(), Vec::new()));
            }
        };
        let value = value
            .get_info(info)
            .ok_or(InterpreterError::MissingValue(value))?;
        let def = match *value.kind() {
            SSAKind::Result(statement, _) => units(info, *statement.parent(info)),
            SSAKind::BlockArgument(block, _) => units(info, Some(StatementParent::Block(block))),
            SSAKind::Port(PortParent::DiGraph(graph), _) => {
                units(info, Some(StatementParent::DiGraph(graph)))
            }
            SSAKind::Port(PortParent::UnGraph(graph), _) => {
                units(info, Some(StatementParent::UnGraph(graph)))
            }
        };
        let uses = value
            .uses()
            .iter()
            .map(|site| match *site {
                Use::StatementOperand { stmt, .. } => units(info, *stmt.parent(info)),
                Use::DiGraphYield { graph, .. } => {
                    units(info, Some(StatementParent::DiGraph(graph)))
                }
            })
            .collect();
        Ok((def, uses))
    }
}

/// The units enclosing a site whose parent is `parent`, innermost first.
fn units<L: Dialect>(info: &StageInfo<L>, mut parent: Option<StatementParent>) -> UnitChain {
    let mut chain = UnitChain::new();
    while let Some(next) = parent {
        let owner = match next {
            StatementParent::Block(block) => {
                chain.push(Body::Block(block));
                // A CFG block is the outermost unit; a structured body block
                // belongs to its owning statement's unit.
                match block.get_info(info).and_then(|block| block.parent()) {
                    Some(BlockParent::Statement(owner)) => Some(owner),
                    _ => None,
                }
            }
            StatementParent::DiGraph(graph) => {
                chain.push(Body::DiGraph(graph));
                graph.get_info(info).and_then(|graph| graph.parent())
            }
            StatementParent::UnGraph(graph) => {
                graph.get_info(info).and_then(|graph| graph.parent())
            }
            // A module is a container, not an analysis unit.
            StatementParent::Module(_) => None,
        };
        parent = owner.and_then(|owner| *owner.parent(info));
    }
    chain
}

fn validate_return_boundary<L: Dialect>(
    info: &StageInfo<L>,
    statement: Statement,
    work_body: Body,
) -> Result<(), InterpreterError> {
    let mut parent = *statement.parent(info);
    if matches!(parent, Some(StatementParent::DiGraph(_))) {
        return Err(InterpreterError::Custom("return inside a digraph body"));
    }
    while let Some(StatementParent::Block(block)) = parent {
        if Body::Block(block) == work_body {
            return Ok(());
        }
        let owner = match block.get_info(info).and_then(|block| block.parent()) {
            Some(BlockParent::Statement(owner)) => Some(owner),
            Some(BlockParent::CFG(cfg)) => cfg.get_info(info).and_then(|cfg| cfg.parent()),
            None => None,
        };
        parent = owner.and_then(|owner| *owner.parent(info));
    }
    match parent {
        Some(StatementParent::DiGraph(_)) => Err(InterpreterError::Custom(
            "return bubbled into a digraph body",
        )),
        Some(StatementParent::UnGraph(_)) => Err(InterpreterError::Custom(
            "return bubbled into an ungraph body",
        )),
        _ => Ok(()),
    }
}

/// Blocks directly selected as dense fixpoint owners by an analysis root.
/// Graph bodies have no block-owner interpretation and fail explicitly.
pub struct DirectBodyBlocks(pub Body);

impl<S, L> StageAction<S, L> for DirectBodyBlocks
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = Vec<Block>;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        Ok(match self.0 {
            Body::CFG(cfg) => cfg.blocks(info).collect(),
            Body::Block(block) => vec![block],
            body @ (Body::DiGraph(_) | Body::UnGraph(_)) => {
                return Err(InterpreterError::NoDefaultWalker(body));
            }
        })
    }
}

/// One step of a body-containment walk: the statements directly in this body
/// part and the child body parts reached from it. Bodies of nested callable
/// definitions are not children: they belong to their own callable.
pub struct BodyContents {
    pub statements: Vec<Statement>,
    pub children: Vec<Body>,
}

pub struct BodyContentsQuery(pub Body);

impl<S, L> StageAction<S, L> for BodyContentsQuery
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect + HasCallableBody,
    for<'a> L: HasBlocks<'a> + HasCFG<'a> + HasDigraphs<'a> + HasUngraphs<'a>,
{
    type Output = BodyContents;
    type Error = InterpreterError;

    fn run(
        &mut self,
        stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        let body = self.0;
        let missing = || match body {
            Body::Block(block) => InterpreterError::MissingBlock(block),
            Body::DiGraph(graph) => InterpreterError::MissingDiGraph { stage, graph },
            body => InterpreterError::MissingBody { stage, body },
        };
        let statements: Vec<Statement> = body.statements(info).ok_or_else(missing)?.collect();
        // A CFG holds blocks, not statements: each block is a child part.
        let mut children: Vec<Body> = match body {
            Body::CFG(cfg) => cfg.blocks(info).map(Body::Block).collect(),
            _ => Vec::new(),
        };

        for &statement in &statements {
            let definition = statement.definition(info);
            // A nested callable definition is its own analysis context: its
            // bodies are reached by calling it, never by containment.
            if definition.callable_body().is_some() {
                continue;
            }
            children.extend(definition.blocks().copied().map(Body::Block));
            children.extend(definition.cfgs().copied().map(Body::CFG));
            children.extend(definition.digraphs().copied().map(Body::DiGraph));
            children.extend(definition.ungraphs().copied().map(Body::UnGraph));
        }

        Ok(BodyContents {
            statements,
            children,
        })
    }
}

/// The SSA values a body defines at its own level, without entering nested
/// bodies: its inputs (block arguments or graph ports, in declaration order)
/// and its statements' results.
pub struct BodyValues {
    pub inputs: Vec<SSAValue>,
    pub results: Vec<SSAValue>,
}

pub struct BodyValuesQuery(pub Body);

impl<S, L> StageAction<S, L> for BodyValuesQuery
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = BodyValues;
    type Error = InterpreterError;

    fn run(
        &mut self,
        stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        let body = self.0;
        let missing = || InterpreterError::MissingBody { stage, body };
        let inputs = body.inputs(info).ok_or_else(missing)?.collect();
        let results = body
            .statements(info)
            .ok_or_else(missing)?
            .flat_map(|statement| {
                statement
                    .definition(info)
                    .results()
                    .copied()
                    .map(SSAValue::from)
                    .collect::<Vec<_>>()
            })
            .collect();
        Ok(BodyValues { inputs, results })
    }
}

/// Resolve a stage-local symbol to its interned name.
pub struct ResolveSymbolName(pub Symbol);

impl<S, L> StageAction<S, L> for ResolveSymbolName
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect,
{
    type Output = Option<String>;
    type Error = InterpreterError;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        Ok(info.symbol_table().resolve(self.0).cloned())
    }
}

/// Bound bundle for stage enums usable by interpreter engines.
///
/// Satisfied automatically by stages whose dialects implement `HasCallableBody`,
/// including derived dialects with no callables. Manual dialects provide that
/// structural capability when used here; no interpreter or semantic rules
/// are required for these queries.
pub trait StageQuery:
    StageMeta
    + SupportsStageDispatch<BlockParams, Vec<SSAValue>, InterpreterError>
    + SupportsStageDispatch<FirstStatement, Option<Statement>, InterpreterError>
    + SupportsStageDispatch<NextStatement, Option<Statement>, InterpreterError>
    + SupportsStageDispatch<LastStatement, Option<Statement>, InterpreterError>
    + SupportsStageDispatch<PreviousStatement, Option<Statement>, InterpreterError>
    + SupportsStageDispatch<CFGEntry, Option<Block>, InterpreterError>
    + SupportsStageDispatch<
        UniqueSpecialization,
        Result<SpecializedFunction, InterpreterError>,
        InterpreterError,
    > + SupportsStageDispatch<ValidateSpecialization, (), InterpreterError>
    + SupportsStageDispatch<CallableBodyQuery, Body, InterpreterError>
    + SupportsStageDispatch<ResolveSymbolName, Option<String>, InterpreterError>
    + SupportsStageDispatch<ValueKind, SSAKind, InterpreterError>
    + SupportsStageDispatch<TerminatorArguments, TerminatorArgs, InterpreterError>
    + SupportsStageDispatch<
        BlockArgumentPredecessors,
        BlockArgumentPredecessorStatements,
        InterpreterError,
    > + SupportsStageDispatch<GraphPortOwner, Statement, InterpreterError>
    + SupportsStageDispatch<ValueUnits, (UnitChain, Vec<UnitChain>), InterpreterError>
    + SupportsStageDispatch<DirectBodyBlocks, Vec<Block>, InterpreterError>
    + SupportsStageDispatch<BodyContentsQuery, BodyContents, InterpreterError>
    + SupportsStageDispatch<BodyValuesQuery, BodyValues, InterpreterError>
    + SupportsStageDispatch<DiGraphBoundary, Vec<SSAValue>, InterpreterError>
    + SupportsStageDispatch<DiGraphWalkQuery, GraphWalkPlan, InterpreterError>
{
}

impl<S> StageQuery for S where
    S: StageMeta
        + SupportsStageDispatch<BlockParams, Vec<SSAValue>, InterpreterError>
        + SupportsStageDispatch<FirstStatement, Option<Statement>, InterpreterError>
        + SupportsStageDispatch<NextStatement, Option<Statement>, InterpreterError>
        + SupportsStageDispatch<LastStatement, Option<Statement>, InterpreterError>
        + SupportsStageDispatch<PreviousStatement, Option<Statement>, InterpreterError>
        + SupportsStageDispatch<CFGEntry, Option<Block>, InterpreterError>
        + SupportsStageDispatch<
            UniqueSpecialization,
            Result<SpecializedFunction, InterpreterError>,
            InterpreterError,
        > + SupportsStageDispatch<ValidateSpecialization, (), InterpreterError>
        + SupportsStageDispatch<CallableBodyQuery, Body, InterpreterError>
        + SupportsStageDispatch<ResolveSymbolName, Option<String>, InterpreterError>
        + SupportsStageDispatch<ValueKind, SSAKind, InterpreterError>
        + SupportsStageDispatch<TerminatorArguments, TerminatorArgs, InterpreterError>
        + SupportsStageDispatch<
            BlockArgumentPredecessors,
            BlockArgumentPredecessorStatements,
            InterpreterError,
        > + SupportsStageDispatch<GraphPortOwner, Statement, InterpreterError>
        + SupportsStageDispatch<ValueUnits, (UnitChain, Vec<UnitChain>), InterpreterError>
        + SupportsStageDispatch<DirectBodyBlocks, Vec<Block>, InterpreterError>
        + SupportsStageDispatch<BodyContentsQuery, BodyContents, InterpreterError>
        + SupportsStageDispatch<BodyValuesQuery, BodyValues, InterpreterError>
        + SupportsStageDispatch<DiGraphBoundary, Vec<SSAValue>, InterpreterError>
        + SupportsStageDispatch<DiGraphWalkQuery, GraphWalkPlan, InterpreterError>
{
}
// TODO: add caching (with red-green tree) to avoid repeated queries for the same stage and block/statement.
// Run a stage action against the stage with id `stage`.
pub(crate) fn dispatch<S, A, R>(
    program: &Program<S>,
    stage: CompileStage,
    mut action: A,
) -> Result<R, InterpreterError>
where
    S: StageMeta + SupportsStageDispatch<A, R, InterpreterError>,
{
    let info = program
        .stage(stage)
        .ok_or_else(|| match program.stage_status(stage) {
            Some(status) => InterpreterError::UnavailableStage(stage, status),
            None => InterpreterError::MissingStage(stage),
        })?;
    S::dispatch_stage_action(info, stage, &mut action)?
        .ok_or(InterpreterError::MissingStageInfo(stage))
}

pub(crate) fn block_params<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    block: Block,
) -> Result<Vec<SSAValue>, InterpreterError> {
    dispatch(program, stage, BlockParams(block))
}

pub(crate) fn first_statement<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    block: Block,
) -> Result<Option<Statement>, InterpreterError> {
    dispatch(program, stage, FirstStatement(block))
}

pub(crate) fn next_statement<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    block: Block,
    after: Statement,
) -> Result<Option<Statement>, InterpreterError> {
    dispatch(program, stage, NextStatement { block, after })
}

pub(crate) fn last_statement<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    block: Block,
) -> Result<Option<Statement>, InterpreterError> {
    dispatch(program, stage, LastStatement(block))
}

pub(crate) fn previous_statement<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    block: Block,
    before: Statement,
) -> Result<Option<Statement>, InterpreterError> {
    dispatch(program, stage, PreviousStatement { block, before })
}

pub(crate) fn cfg_entry<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    cfg: CFG,
) -> Result<Option<Block>, InterpreterError> {
    dispatch(program, stage, CFGEntry(cfg))
}

pub(crate) fn unique_specialization<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    staged: StagedFunction,
) -> Result<SpecializedFunction, InterpreterError> {
    dispatch(program, stage, UniqueSpecialization(staged))?
}

pub(crate) fn validate_specialization<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    specialized: SpecializedFunction,
) -> Result<(), InterpreterError> {
    dispatch(program, stage, ValidateSpecialization(specialized))
}

pub(crate) fn callable_body<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    specialized: SpecializedFunction,
) -> Result<Body, InterpreterError> {
    dispatch(program, stage, CallableBodyQuery(specialized))
}

pub(crate) fn resolve_symbol_name<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    symbol: Symbol,
) -> Result<Option<String>, InterpreterError> {
    dispatch(program, stage, ResolveSymbolName(symbol))
}

pub(crate) fn value_kind<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    value: SSAValue,
) -> Result<SSAKind, InterpreterError> {
    dispatch(program, stage, ValueKind(value))
}

pub(crate) fn terminator_arguments<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    block: Block,
) -> Result<TerminatorArgs, InterpreterError> {
    dispatch(program, stage, TerminatorArguments(block))
}

pub(crate) fn block_argument_predecessors<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    block: Block,
) -> Result<BlockArgumentPredecessorStatements, InterpreterError> {
    dispatch(program, stage, BlockArgumentPredecessors(block))
}

pub(crate) fn graph_port_owner<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    parent: PortParent,
) -> Result<Statement, InterpreterError> {
    dispatch(program, stage, GraphPortOwner(parent))
}

pub(crate) fn value_units<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    value: SSAValue,
) -> Result<(UnitChain, Vec<UnitChain>), InterpreterError> {
    dispatch(program, stage, ValueUnits::Value(value))
}

pub(crate) fn check_return_boundary<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    statement: Statement,
    work_body: Body,
) -> Result<(), InterpreterError> {
    dispatch(
        program,
        stage,
        ValueUnits::ReturnBoundary {
            statement,
            work_body,
        },
    )
    .map(|_| ())
}

pub(crate) fn digraph_walk_plan<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    graph: kirin_ir::DiGraph,
) -> Result<GraphWalkPlan, InterpreterError> {
    dispatch(program, stage, DiGraphWalkQuery(graph))
}

pub(crate) fn direct_body_blocks<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    body: Body,
) -> Result<Vec<Block>, InterpreterError> {
    dispatch(program, stage, DirectBodyBlocks(body))
}

pub(crate) fn body_contents<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    body: Body,
) -> Result<BodyContents, InterpreterError> {
    dispatch(program, stage, BodyContentsQuery(body))
}

pub(crate) fn body_values<S: StageQuery>(
    program: &Program<S>,
    stage: CompileStage,
    body: Body,
) -> Result<BodyValues, InterpreterError> {
    dispatch(program, stage, BodyValuesQuery(body))
}
