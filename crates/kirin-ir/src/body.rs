use crate::{
    Block, BlockArgument, CFG, DiGraph, Dialect, GetInfo, Port, SSAValue, StageInfo, Statement,
    UnGraph,
};

/// A handle to one of Kirin's computation representations.
///
/// The owning operation determines the body's meaning. This sum records its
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
    /// The SSA values at the input boundary, in declaration order.
    ///
    /// For a block these are its arguments. A CFG contributes only its
    /// entry block's arguments (none for an empty CFG). Graphs contribute
    /// all ports, including captures after the edge ports.
    pub fn inputs<L: Dialect>(self, stage: &StageInfo<L>) -> impl Iterator<Item = SSAValue> + '_ {
        let (args, ports): (&[BlockArgument], &[Port]) = match self {
            Self::Block(block) => (block.expect_info(stage).arguments(), &[]),
            Self::CFG(cfg) => {
                let args = cfg
                    .blocks(stage)
                    .next()
                    .map(|block| block.expect_info(stage).arguments())
                    .unwrap_or_default();
                (args, &[])
            }
            Self::DiGraph(graph) => (&[], graph.expect_info(stage).ports()),
            Self::UnGraph(graph) => (&[], graph.expect_info(stage).ports()),
        };
        args.iter()
            .copied()
            .map(SSAValue::from)
            .chain(ports.iter().copied().map(SSAValue::from))
    }

    /// Direct statements in storage order, without entering nested bodies.
    ///
    /// Visits each block's non-terminator chain in layout order or each
    /// graph's nodes in member order. This excludes undirected edge
    /// statements. It does not follow branches or topologically sort nodes.
    /// Use [`Block::terminator`] and graph `members()` for the excluded items.
    pub fn statements<L: Dialect>(
        self,
        stage: &StageInfo<L>,
    ) -> impl Iterator<Item = Statement> + '_ {
        // Keep just the active iterator on the stack, including the lazy
        // block traversal for a CFG.
        enum Iter<B, C, D, U> {
            Block(B),
            Cfg(C),
            Directed(D),
            Undirected(U),
        }
        let mut iter = match self {
            Self::Block(block) => Iter::Block(block.statements(stage)),
            Self::CFG(cfg) => Iter::Cfg(cfg.blocks(stage).flat_map(|b| b.statements(stage))),
            Self::DiGraph(graph) => Iter::Directed(graph.expect_info(stage).nodes()),
            Self::UnGraph(graph) => Iter::Undirected(graph.expect_info(stage).nodes()),
        };
        std::iter::from_fn(move || match &mut iter {
            Iter::Block(i) => i.next(),
            Iter::Cfg(i) => i.next(),
            Iter::Directed(i) => i.next(),
            Iter::Undirected(i) => i.next(),
        })
    }

    /// The first statement of this body, or `None` if it is empty: a
    /// `CFG`'s is the first statement of its first non-empty block, and a
    /// graph's is its first member. This traversal includes terminators
    /// and edge members, which [`Body::statements`] skips.
    pub fn first_statement<L: Dialect>(&self, stage: &StageInfo<L>) -> Option<Statement> {
        match self {
            Body::Block(block) => block.first_statement(stage),
            Body::CFG(cfg) => cfg
                .blocks(stage)
                .find_map(|block| block.first_statement(stage)),
            Body::DiGraph(graph) => graph.get_info(stage)?.first_member(),
            Body::UnGraph(graph) => graph.get_info(stage)?.first_member(),
        }
    }
}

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
/// `#[wraps]` definitions delegate to their wrapped operation automatically.
/// Merely owning a body does not imply callability.
///
/// This capability is independent of [`crate::HasSignature`]: a lambda can
/// expose a body without a stored signature, and an external declaration can
/// carry a signature without a Kirin implementation. Discovery neither binds
/// forward arguments nor seeds a backward analysis.
pub trait HasCallableBody {
    fn callable_body(&self) -> Option<Body>;
}
