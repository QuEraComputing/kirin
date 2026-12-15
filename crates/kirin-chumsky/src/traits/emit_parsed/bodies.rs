//! Bodies between their header and their statements, and once finished.
use kirin_ir::{Block, CFG, DiGraph, Dialect, UnGraph};

use crate::ast::Region;
use crate::traits::EmitError;

/// A body whose header is emitted, waiting for its statements.
pub struct OpenBody<L: Dialect> {
    pub(super) kind: OpenKind<L>,
}

/// A CFG member block: its name, its emitted argument types, its statements.
pub(super) type Member<L> = (String, Vec<(String, <L as Dialect>::Type)>, Region);

pub(super) enum OpenKind<L: Dialect> {
    /// A standalone block, in a scope of its own.
    Block { block: Block, region: Region },
    /// A CFG, whose blocks share one scope.
    Cfg {
        stubs: Vec<Block>,
        members: Vec<Member<L>>,
    },
    /// A directed graph in its own scope, recording forward references in it
    /// when they are allowed.
    DiGraph {
        graph: DiGraph,
        region: Region,
        forward: Option<usize>,
    },
    /// An undirected graph in its own scope, which allows forward references.
    UnGraph {
        graph: UnGraph,
        region: Region,
        forward: usize,
    },
}

impl<L: Dialect> OpenBody<L> {
    pub(crate) fn block(block: Block, region: Region) -> Self {
        Self {
            kind: OpenKind::Block { block, region },
        }
    }

    pub(crate) fn cfg(stubs: Vec<Block>, members: Vec<Member<L>>) -> Self {
        Self {
            kind: OpenKind::Cfg { stubs, members },
        }
    }

    pub(crate) fn digraph(graph: DiGraph, region: Region, forward: Option<usize>) -> Self {
        Self {
            kind: OpenKind::DiGraph {
                graph,
                region,
                forward,
            },
        }
    }

    pub(crate) fn ungraph(graph: UnGraph, region: Region, forward: usize) -> Self {
        Self {
            kind: OpenKind::UnGraph {
                graph,
                region,
                forward,
            },
        }
    }
}

/// A finished body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Block(Block),
    CFG(CFG),
    DiGraph(DiGraph),
    UnGraph(UnGraph),
}

/// A statement's finished bodies, in the order it opened them.
///
/// Pass `&mut Bodies::default()` to [`emit_statement`] when emitting a
/// statement with no regions directly from a parser output. For statements
/// with nested regions, use [`emit_parsed`] to open and finish their bodies.
///
/// [`emit_statement`]: crate::HasParserEmitIR::emit_statement
/// [`emit_parsed`]: crate::HasParserEmitIR::emit_parsed
#[derive(Default)]
pub struct Bodies(pub(super) std::vec::IntoIter<Body>);

impl Bodies {
    fn next(&mut self, expected: &str) -> Result<Body, EmitError> {
        self.0
            .next()
            .ok_or_else(|| EmitError::Custom(format!("missing {expected} body")))
    }

    fn mismatch(expected: &str, found: Body) -> EmitError {
        EmitError::Custom(format!("expected a {expected} body, found {found:?}"))
    }

    pub fn block(&mut self) -> Result<Block, EmitError> {
        match self.next("block")? {
            Body::Block(block) => Ok(block),
            other => Err(Self::mismatch("block", other)),
        }
    }

    pub fn cfg(&mut self) -> Result<CFG, EmitError> {
        match self.next("cfg")? {
            Body::CFG(cfg) => Ok(cfg),
            other => Err(Self::mismatch("cfg", other)),
        }
    }

    pub fn digraph(&mut self) -> Result<DiGraph, EmitError> {
        match self.next("digraph")? {
            Body::DiGraph(graph) => Ok(graph),
            other => Err(Self::mismatch("digraph", other)),
        }
    }

    pub fn ungraph(&mut self) -> Result<UnGraph, EmitError> {
        match self.next("ungraph")? {
            Body::UnGraph(graph) => Ok(graph),
            other => Err(Self::mismatch("ungraph", other)),
        }
    }
}
