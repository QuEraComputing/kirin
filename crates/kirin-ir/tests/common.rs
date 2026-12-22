//! Unified test dialect for kirin-ir integration tests.
//!
//! `BuilderDialect` consolidates the capabilities of all previous test dialects
//! (TestDialect, RichDialect, GraphDialect, UgDialect) into a single enum that
//! covers: arguments, results, terminators, and edges.

use kirin_ir::*;

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum TestType {
    #[default]
    Any,
    I32,
    I64,
    Qubit,
}

impl std::fmt::Display for TestType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TestType::Any => write!(f, "any"),
            TestType::I32 => write!(f, "i32"),
            TestType::I64 => write!(f, "i64"),
            TestType::Qubit => write!(f, "qubit"),
        }
    }
}

impl Placeholder for TestType {
    fn placeholder() -> Self {
        Self::Any
    }
}

/// A unified dialect covering all builder test scenarios:
///
/// - `Nop`: no operands, no results
/// - `Return`: terminator
/// - `Yield(a)`: terminator reading one operand, with no successor
/// - `Add(a, b)`: two SSAValue operands (block arg substitution, digraph edges)
/// - `Use(a)`: one SSAValue operand (ungraph node)
/// - `Gate(a, b)`: two SSAValue operands (ungraph node)
/// - `Wire(r)`: edge that produces a ResultValue (ungraph edge)
/// - `ParamWire(a, r)`: an edge statement with an operand, which UnGraphs
///   reject
/// - `Split(a, b)`: no operands, two ResultValues (multi-result rewrites)
/// - `Compute(a, r)`: one operand, one result — a non-terminator that both
///   reads and defines values
/// - `Isolated`: no operands, no results (ungraph isolated node)
/// - `Branch(target, args)`: one-successor terminator forwarding `args` to
///   the target's block arguments
/// - `CondBranch(a, a_args, b, b_args)`: two-successor terminator forwarding
///   `a_args` and `b_args` to its targets' block arguments
/// - `Invoke(r)`: a terminator defining a result, which an
///   `InsertionPoint::Terminator` rejects
/// - `Fork(target)`: a non-terminator carrying a successor, which is invalid
///   IR; exists to test that verification reports it
/// - `BadBranch(target)`: a terminator whose `BranchStatement` breaks the
///   contract by giving no operand list; exists to test that block-argument
///   edits reject it
/// - `OwnBlocks(a, b)`: structurally owns two blocks
/// - `OwnCFG(cfg)`: structurally owns one CFG
/// - `OwnGraphs(dg, ug)`: structurally owns one directed and one undirected graph
/// - `Define(sig)`: a function definition that declares `sig`; the only
///   variant usable as a specialization's definition
/// - `OwnDiGraph(dg)` / `OwnUnGraph(ug)`: structurally owns one graph of a kind
/// - `PanicsOnArguments`: panics when asked for its operands, as a faulty
///   dialect might while a session's metadata is derived
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum BuilderDialect {
    Nop,
    Return,
    Yield(SSAValue),
    Add(SSAValue, SSAValue),
    Use(SSAValue),
    Gate(SSAValue, SSAValue),
    Wire(ResultValue),
    ParamWire(SSAValue, ResultValue),
    Split(ResultValue, ResultValue),
    Compute(SSAValue, ResultValue),
    Isolated,
    Branch(Successor, Vec<SSAValue>),
    CondBranch(Successor, Vec<SSAValue>, Successor, Vec<SSAValue>),
    Invoke(ResultValue),
    Fork(Successor),
    BadBranch(Successor),
    OwnBlocks(Block, Block),
    OwnCFG(CFG),
    OwnGraphs(DiGraph, UnGraph),
    OwnDiGraph(DiGraph),
    OwnUnGraph(UnGraph),
    Define(Signature<TestType>),
    PanicsOnArguments,
}

impl<'a> HasArguments<'a> for BuilderDialect {
    type Iter = std::vec::IntoIter<&'a SSAValue>;
    fn arguments(&'a self) -> Self::Iter {
        match self {
            BuilderDialect::Add(a, b) | BuilderDialect::Gate(a, b) => vec![a, b].into_iter(),
            BuilderDialect::Use(a)
            | BuilderDialect::Yield(a)
            | BuilderDialect::Compute(a, _)
            | BuilderDialect::ParamWire(a, _) => vec![a].into_iter(),
            BuilderDialect::Branch(_, args) => args.iter().collect::<Vec<_>>().into_iter(),
            BuilderDialect::CondBranch(_, a, _, b) => {
                a.iter().chain(b).collect::<Vec<_>>().into_iter()
            }
            BuilderDialect::PanicsOnArguments => panic!("PanicsOnArguments has no operands"),
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasArgumentsMut<'a> for BuilderDialect {
    type IterMut = std::vec::IntoIter<&'a mut SSAValue>;
    fn arguments_mut(&'a mut self) -> Self::IterMut {
        match self {
            BuilderDialect::Add(a, b) | BuilderDialect::Gate(a, b) => vec![a, b].into_iter(),
            BuilderDialect::Use(a)
            | BuilderDialect::Yield(a)
            | BuilderDialect::Compute(a, _)
            | BuilderDialect::ParamWire(a, _) => vec![a].into_iter(),
            BuilderDialect::Branch(_, args) => args.iter_mut().collect::<Vec<_>>().into_iter(),
            BuilderDialect::CondBranch(_, a, _, b) => {
                a.iter_mut().chain(b).collect::<Vec<_>>().into_iter()
            }
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasResults<'a> for BuilderDialect {
    type Iter = std::vec::IntoIter<&'a ResultValue>;
    fn results(&'a self) -> Self::Iter {
        match self {
            BuilderDialect::Wire(r)
            | BuilderDialect::Invoke(r)
            | BuilderDialect::Compute(_, r)
            | BuilderDialect::ParamWire(_, r) => vec![r].into_iter(),
            BuilderDialect::Split(a, b) => vec![a, b].into_iter(),
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasArgumentFields<'a> for BuilderDialect {
    type Iter = std::vec::IntoIter<ValueField<'a, SSAValue>>;
    fn argument_fields(&'a self) -> Self::Iter {
        match self {
            BuilderDialect::Add(a, b) | BuilderDialect::Gate(a, b) => {
                vec![ValueField::Single(a), ValueField::Single(b)].into_iter()
            }
            BuilderDialect::Use(a)
            | BuilderDialect::Yield(a)
            | BuilderDialect::Compute(a, _)
            | BuilderDialect::ParamWire(a, _) => vec![ValueField::Single(a)].into_iter(),
            BuilderDialect::Branch(_, args) => vec![ValueField::Multiple(args)].into_iter(),
            BuilderDialect::CondBranch(_, a, _, b) => {
                vec![ValueField::Multiple(a), ValueField::Multiple(b)].into_iter()
            }
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasResultFields<'a> for BuilderDialect {
    type Iter = std::vec::IntoIter<ValueField<'a, ResultValue>>;
    fn result_fields(&'a self) -> Self::Iter {
        match self {
            BuilderDialect::Wire(r)
            | BuilderDialect::Invoke(r)
            | BuilderDialect::Compute(_, r)
            | BuilderDialect::ParamWire(_, r) => vec![ValueField::Single(r)].into_iter(),
            BuilderDialect::Split(a, b) => {
                vec![ValueField::Single(a), ValueField::Single(b)].into_iter()
            }
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasResultsMut<'a> for BuilderDialect {
    type IterMut = std::vec::IntoIter<&'a mut ResultValue>;
    fn results_mut(&'a mut self) -> Self::IterMut {
        match self {
            BuilderDialect::Wire(r)
            | BuilderDialect::Invoke(r)
            | BuilderDialect::Compute(_, r)
            | BuilderDialect::ParamWire(_, r) => vec![r].into_iter(),
            BuilderDialect::Split(a, b) => vec![a, b].into_iter(),
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasSymbols<'a> for BuilderDialect {
    type Iter = std::iter::Empty<&'a Symbol>;
    fn symbols(&'a self) -> Self::Iter {
        std::iter::empty()
    }
}

impl<'a> HasSymbolsMut<'a> for BuilderDialect {
    type IterMut = std::iter::Empty<&'a mut Symbol>;
    fn symbols_mut(&'a mut self) -> Self::IterMut {
        std::iter::empty()
    }
}

impl<'a> HasBlocks<'a> for BuilderDialect {
    type Iter = std::vec::IntoIter<&'a Block>;
    fn blocks(&'a self) -> Self::Iter {
        match self {
            BuilderDialect::OwnBlocks(a, b) => vec![a, b].into_iter(),
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasBlocksMut<'a> for BuilderDialect {
    type IterMut = std::vec::IntoIter<&'a mut Block>;
    fn blocks_mut(&'a mut self) -> Self::IterMut {
        match self {
            BuilderDialect::OwnBlocks(a, b) => vec![a, b].into_iter(),
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasSuccessors<'a> for BuilderDialect {
    type Iter = std::vec::IntoIter<&'a Successor>;
    fn successors(&'a self) -> Self::Iter {
        match self {
            BuilderDialect::Branch(target, _)
            | BuilderDialect::Fork(target)
            | BuilderDialect::BadBranch(target) => vec![target].into_iter(),
            BuilderDialect::CondBranch(a, _, b, _) => vec![a, b].into_iter(),
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasSuccessorsMut<'a> for BuilderDialect {
    type IterMut = std::vec::IntoIter<&'a mut Successor>;
    fn successors_mut(&'a mut self) -> Self::IterMut {
        match self {
            BuilderDialect::Branch(target, _)
            | BuilderDialect::Fork(target)
            | BuilderDialect::BadBranch(target) => vec![target].into_iter(),
            BuilderDialect::CondBranch(a, _, b, _) => vec![a, b].into_iter(),
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasCFG<'a> for BuilderDialect {
    type Iter = std::vec::IntoIter<&'a CFG>;
    fn cfgs(&'a self) -> Self::Iter {
        match self {
            BuilderDialect::OwnCFG(cfg) => vec![cfg].into_iter(),
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasCFGMut<'a> for BuilderDialect {
    type IterMut = std::vec::IntoIter<&'a mut CFG>;
    fn cfgs_mut(&'a mut self) -> Self::IterMut {
        match self {
            BuilderDialect::OwnCFG(cfg) => vec![cfg].into_iter(),
            _ => vec![].into_iter(),
        }
    }
}

impl IsTerminator for BuilderDialect {
    fn is_terminator(&self) -> bool {
        matches!(
            self,
            BuilderDialect::Return
                | BuilderDialect::Yield(_)
                | BuilderDialect::Branch(..)
                | BuilderDialect::CondBranch(..)
                | BuilderDialect::BadBranch(_)
                | BuilderDialect::Invoke(_)
        )
    }
}

impl IsConstant for BuilderDialect {
    fn is_constant(&self) -> bool {
        false
    }
}

impl IsPure for BuilderDialect {
    fn is_pure(&self) -> bool {
        true
    }
}

impl IsSpeculatable for BuilderDialect {
    fn is_speculatable(&self) -> bool {
        true
    }
}

impl<'a> HasDigraphs<'a> for BuilderDialect {
    type Iter = std::vec::IntoIter<&'a DiGraph>;
    fn digraphs(&'a self) -> Self::Iter {
        match self {
            BuilderDialect::OwnGraphs(graph, _) | BuilderDialect::OwnDiGraph(graph) => {
                vec![graph].into_iter()
            }
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasDigraphsMut<'a> for BuilderDialect {
    type IterMut = std::vec::IntoIter<&'a mut DiGraph>;
    fn digraphs_mut(&'a mut self) -> Self::IterMut {
        match self {
            BuilderDialect::OwnGraphs(graph, _) | BuilderDialect::OwnDiGraph(graph) => {
                vec![graph].into_iter()
            }
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasUngraphs<'a> for BuilderDialect {
    type Iter = std::vec::IntoIter<&'a UnGraph>;
    fn ungraphs(&'a self) -> Self::Iter {
        match self {
            BuilderDialect::OwnGraphs(_, graph) | BuilderDialect::OwnUnGraph(graph) => {
                vec![graph].into_iter()
            }
            _ => vec![].into_iter(),
        }
    }
}

impl<'a> HasUngraphsMut<'a> for BuilderDialect {
    type IterMut = std::vec::IntoIter<&'a mut UnGraph>;
    fn ungraphs_mut(&'a mut self) -> Self::IterMut {
        match self {
            BuilderDialect::OwnGraphs(_, graph) | BuilderDialect::OwnUnGraph(graph) => {
                vec![graph].into_iter()
            }
            _ => vec![].into_iter(),
        }
    }
}

impl IsEdge for BuilderDialect {
    fn is_edge(&self) -> bool {
        matches!(
            self,
            BuilderDialect::Wire(_) | BuilderDialect::ParamWire(..)
        )
    }
}

#[allow(dead_code)]
impl BuilderDialect {
    /// An unconditional branch to `target` that forwards no operands.
    pub fn branch_no_operands(target: Block) -> Self {
        BuilderDialect::Branch(Successor::from_block(target), vec![])
    }

    /// A conditional branch to `a` or `b` that forwards no operands.
    pub fn cond_branch_no_operands(a: Block, b: Block) -> Self {
        BuilderDialect::CondBranch(
            Successor::from_block(a),
            vec![],
            Successor::from_block(b),
            vec![],
        )
    }
}

/// Every successor slot of a branch exposes its operand list, except
/// `BadBranch`'s, which breaks the contract on purpose.
impl BranchStatement for BuilderDialect {
    fn successor_operands(&self, index: usize) -> Option<&[SSAValue]> {
        match (self, index) {
            (BuilderDialect::Branch(_, args), 0)
            | (BuilderDialect::CondBranch(_, args, _, _), 0)
            | (BuilderDialect::CondBranch(_, _, _, args), 1) => Some(args),
            _ => None,
        }
    }

    fn successor_operands_mut(&mut self, index: usize) -> Option<&mut Vec<SSAValue>> {
        match (self, index) {
            (BuilderDialect::Branch(_, args), 0)
            | (BuilderDialect::CondBranch(_, args, _, _), 0)
            | (BuilderDialect::CondBranch(_, _, _, args), 1) => Some(args),
            _ => None,
        }
    }
}

impl HasSignature<BuilderDialect> for BuilderDialect {
    fn signature(&self) -> Option<&Signature<TestType>> {
        match self {
            BuilderDialect::Define(sig) => Some(sig),
            _ => None,
        }
    }
}

/// No statement takes its results from yields.
impl YieldsIntoResults for BuilderDialect {
    fn without_results(&self, _dropped: &[usize]) -> Option<Self> {
        None
    }
    fn without_yielded(&self, _dropped: &[usize]) -> Option<Self> {
        None
    }
    fn results_from_yields(&self) -> Option<ResultsFromYields> {
        None
    }
}

impl Dialect for BuilderDialect {
    type Type = TestType;
    type Signatures = ShapeSemantics;
}

/// Create a Wire edge statement that produces a ResultValue.
#[allow(dead_code)]
pub fn make_wire(stage: &mut BuilderStageInfo<BuilderDialect>) -> (Statement, SSAValue) {
    let result = stage.statement_result().ty(TestType::Qubit).new();
    let stmt = stage
        .statement()
        .definition(BuilderDialect::Wire(result))
        .new();
    (stmt, result.into())
}

/// Create a `Split` statement with two freshly allocated result values.
///
/// Both results start as `Unresolved(Result)` placeholders; the statement
/// builder binds them to the statement once its id exists.
#[allow(dead_code)]
pub fn make_split(stage: &mut BuilderStageInfo<BuilderDialect>) -> (Statement, SSAValue, SSAValue) {
    let a = stage.statement_result().ty(TestType::I32).new();
    let b = stage.statement_result().ty(TestType::I32).new();
    let stmt = stage
        .statement()
        .definition(BuilderDialect::Split(a, b))
        .new();
    (stmt, a.into(), b.into())
}

/// Create a `Compute` statement reading `operand`, with one freshly allocated
/// `I32` result.
#[allow(dead_code)]
pub fn make_compute(
    stage: &mut BuilderStageInfo<BuilderDialect>,
    operand: SSAValue,
) -> (Statement, SSAValue) {
    let result = stage.statement_result().ty(TestType::I32).new();
    let stmt = stage
        .statement()
        .definition(BuilderDialect::Compute(operand, result))
        .new();
    (stmt, result.into())
}

/// Create a new BuilderStageInfo with the unified BuilderDialect.
#[allow(dead_code)]
pub fn new_stage() -> BuilderStageInfo<BuilderDialect> {
    BuilderStageInfo::default()
}

/// The interface signature `(any) -> any`.
#[allow(dead_code)]
pub fn any_sig() -> Signature<TestType> {
    Signature::new()
        .takes([TestType::Any])
        .returns(TestType::Any)
}

/// A definition statement declaring `sig`.
#[allow(dead_code)]
pub fn define(
    stage: &mut impl AsBuildStage<BuilderDialect>,
    sig: Signature<TestType>,
) -> Statement {
    stage
        .as_build_stage()
        .statement()
        .definition(BuilderDialect::Define(sig))
        .new()
}

/// A position in a [`Rewriter`]'s event log, for checking each edit's events
/// in turn.
#[allow(dead_code)]
#[derive(Default)]
pub struct EventCursor(usize);

#[allow(dead_code)]
impl EventCursor {
    /// Move past every event recorded so far.
    pub fn advance<L: Dialect>(&mut self, rw: &Rewriter<'_, L>) {
        self.0 = rw.events().len();
    }

    /// The events recorded since the cursor's position, moving past them.
    pub fn read_and_advance<L: Dialect>(&mut self, rw: &Rewriter<'_, L>) -> Vec<MutationEvent> {
        let events = rw.events()[self.0..].to_vec();
        self.advance(rw);
        events
    }
}

/// The error [`Rewriter::create`] and [`Rewriter::insert`] return when a
/// statement cannot go at `insertion_pt`, for `reason`.
#[allow(dead_code)]
pub fn cannot_insert(insertion_pt: InsertionPoint, reason: RewriteError) -> RewriteError {
    RewriteError::CannotInsert {
        insertion_pt,
        reason: Box::new(reason),
    }
}

/// The [`MutationEvent::ErasedStatement`] of `stmt`, which died in `parent`.
#[allow(dead_code)]
pub fn erased(stmt: Statement, parent: StatementParent) -> MutationEvent {
    MutationEvent::ErasedStatement {
        stmt,
        parent: Some(parent),
    }
}

/// The [`MutationEvent::ErasedStatement`] of `stmt`, which died in `block`.
#[allow(dead_code)]
pub fn erased_in(stmt: Statement, block: Block) -> MutationEvent {
    erased(stmt, StatementParent::Block(block))
}

impl kirin_ir::HasModuleSymbols for BuilderDialect {}
