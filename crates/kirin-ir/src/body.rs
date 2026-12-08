use std::iter::FusedIterator;
use std::slice;

use crate::node::block::StatementIter;
use crate::node::graph::GraphMember;
use crate::{
    Block, BlockArgument, CFG, DiGraph, Dialect, GetInfo, Port, SSAValue, StageInfo, Statement,
    UnGraph,
};

/// A handle to one of Kirin's computation representations.
///
/// The owning statement determines the body's meaning. This sum records its
/// representation without choosing traversal, binding arguments, or requiring
/// an interpreter. Handles are read in the stage that owns them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Body {
    Block(Block),
    CFG(CFG),
    DiGraph(DiGraph),
    UnGraph(UnGraph),
}

impl Body {
    /// The SSA values at this body's input boundary, in declaration order,
    /// or `None` if the handle is dead in `stage`.
    ///
    /// A block yields its arguments, and a CFG its entry block's arguments
    /// (none for an empty CFG). A non-entry block's arguments are that
    /// block's own inputs: visit it as a [`Body::Block`]. Graphs yield all
    /// ports, captures after the edge ports.
    pub fn inputs<'a, L: Dialect>(
        &self,
        stage: &'a StageInfo<L>,
    ) -> Option<
        impl ExactSizeIterator<Item = SSAValue> + DoubleEndedIterator + FusedIterator + use<'a, L>,
    > {
        Some(match *self {
            Self::Block(block) => Inputs::Args(block.get_info(stage)?.arguments().iter()),
            Self::CFG(cfg) => {
                let entry = cfg.get_info(stage)?.blocks.head().copied();
                let args = match entry {
                    Some(block) => block.get_info(stage)?.arguments(),
                    None => &[],
                };
                Inputs::Args(args.iter())
            }
            Self::DiGraph(graph) => Inputs::Ports(graph.get_info(stage)?.ports().iter()),
            Self::UnGraph(graph) => Inputs::Ports(graph.get_info(stage)?.ports().iter()),
        })
    }

    /// The statements whose parent is this body, without entering nested
    /// bodies, or `None` if the handle is dead in `stage`.
    ///
    /// A block yields its non-terminator chain and then its terminator. A
    /// graph yields every member in member order: `DiGraph` nodes, and
    /// `UnGraph` nodes and edge statements. A CFG directly holds blocks, not
    /// statements, so it yields nothing: visit each of `cfg.blocks(stage)`
    /// as a [`Body::Block`], which keeps the block boundaries, arguments and
    /// terminators a printer or verifier needs.
    ///
    /// Together with [`Body::inputs`], this covers every value a block or
    /// graph defines at its own level. Order is storage order: it does not
    /// follow branches or topologically sort nodes.
    pub fn statements<'a, L: Dialect>(
        &self,
        stage: &'a StageInfo<L>,
    ) -> Option<impl ExactSizeIterator<Item = Statement> + FusedIterator + use<'a, L>> {
        Some(match *self {
            Self::Block(block) => Statements::Block {
                terminator: block.get_info(stage)?.terminator(),
                chain: block.statements(stage),
            },
            Self::CFG(cfg) => {
                cfg.get_info(stage)?;
                Statements::Empty
            }
            Self::DiGraph(graph) => Statements::Graph(graph.get_info(stage)?.member_statements()),
            Self::UnGraph(graph) => Statements::Graph(graph.get_info(stage)?.member_statements()),
        })
    }

    /// The first statement of this body, or `None` if it is empty or the
    /// handle is dead in `stage`: a `CFG`'s is the first statement of its
    /// first non-empty block, and a graph's is its first member. Terminators
    /// and edge members count.
    pub fn first_statement<L: Dialect>(&self, stage: &StageInfo<L>) -> Option<Statement> {
        match self {
            Body::Block(block) => {
                block.get_info(stage)?;
                block.first_statement(stage)
            }
            Body::CFG(cfg) => {
                cfg.get_info(stage)?;
                cfg.blocks(stage)
                    .find_map(|block| block.first_statement(stage))
            }
            Body::DiGraph(graph) => graph.get_info(stage)?.first_member(),
            Body::UnGraph(graph) => graph.get_info(stage)?.first_member(),
        }
    }
}

/// [`Body::inputs`]: one slice, whichever kind the body declares.
enum Inputs<'a> {
    Args(slice::Iter<'a, BlockArgument>),
    Ports(slice::Iter<'a, Port>),
}

impl Iterator for Inputs<'_> {
    type Item = SSAValue;

    fn next(&mut self) -> Option<SSAValue> {
        match self {
            Self::Args(args) => args.next().copied().map(SSAValue::from),
            Self::Ports(ports) => ports.next().copied().map(SSAValue::from),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.len();
        (len, Some(len))
    }
}

impl DoubleEndedIterator for Inputs<'_> {
    fn next_back(&mut self) -> Option<SSAValue> {
        match self {
            Self::Args(args) => args.next_back().copied().map(SSAValue::from),
            Self::Ports(ports) => ports.next_back().copied().map(SSAValue::from),
        }
    }
}

impl ExactSizeIterator for Inputs<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Args(args) => args.len(),
            Self::Ports(ports) => ports.len(),
        }
    }
}

impl FusedIterator for Inputs<'_> {}

/// [`Body::statements`]: the active representation's member walk.
enum Statements<'a, L: Dialect> {
    Block {
        chain: StatementIter<'a, L>,
        terminator: Option<Statement>,
    },
    Graph(indexmap::map::Keys<'a, Statement, GraphMember>),
    Empty,
}

impl<L: Dialect> Iterator for Statements<'_, L> {
    type Item = Statement;

    fn next(&mut self) -> Option<Statement> {
        match self {
            Self::Block { chain, terminator } => chain.next().or_else(|| terminator.take()),
            Self::Graph(members) => members.next().copied(),
            Self::Empty => None,
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.len();
        (len, Some(len))
    }
}

impl<L: Dialect> ExactSizeIterator for Statements<'_, L> {
    fn len(&self) -> usize {
        match self {
            Self::Block { chain, terminator } => chain.len() + usize::from(terminator.is_some()),
            Self::Graph(members) => members.len(),
            Self::Empty => 0,
        }
    }
}

// The chain is exhausted for good once its length reaches zero, and the
// terminator is taken at most once.
impl<L: Dialect> FusedIterator for Statements<'_, L> {}

impl From<Block> for Body {
    fn from(block: Block) -> Self {
        Self::Block(block)
    }
}

impl From<CFG> for Body {
    fn from(cfg: CFG) -> Self {
        Self::CFG(cfg)
    }
}

impl From<DiGraph> for Body {
    fn from(graph: DiGraph) -> Self {
        Self::DiGraph(graph)
    }
}

impl From<UnGraph> for Body {
    fn from(graph: UnGraph) -> Self {
        Self::UnGraph(graph)
    }
}

/// Discover the Kirin body explicitly designated as a definition's call implementation.
///
/// `#[derive(Dialect)]` generates this capability: a direct definition marks
/// one `Block`, `CFG`, `DiGraph`, or `UnGraph` field with
/// `#[kirin(callable_body)]`; an unmarked definition returns `None`.
/// `#[wraps]` definitions delegate to their wrapped statement automatically.
/// Merely owning a body does not imply callability.
///
/// This capability is independent of [`crate::HasSignature`]: a lambda can
/// expose a body without a stored signature, and an external declaration can
/// carry a signature without a Kirin implementation. Discovery neither binds
/// forward arguments nor seeds a backward analysis.
pub trait HasCallableBody {
    fn callable_body(&self) -> Option<Body>;
}
