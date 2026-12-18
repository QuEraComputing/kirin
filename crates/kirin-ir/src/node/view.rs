//! Borrowed graph queries over membership, operands and reverse uses.

use std::{borrow::Cow, ops::Deref};

use petgraph::{Directed, EdgeType, Undirected, stable_graph::StableGraph};
use rustc_hash::FxHashMap;

use crate::{
    DiGraph, DiGraphExtra, Dialect, GetInfo, GraphInfo, GraphMember, PortParent, SSAKind, SSAValue,
    StageInfo, Statement, UnGraph, UnGraphExtra, Use,
};

/// A live graph body borrowed from a stage. Member and port accessors come
/// from [`GraphInfo`]. Queries operate directly on SSA, even if a petgraph
/// is present. A stage edit requires releasing the view first.
pub struct GraphView<'a, L: Dialect, D: EdgeType, Extra> {
    stage: &'a StageInfo<L>,
    info: &'a GraphInfo<L, D, Extra>,
}

impl<L: Dialect, D: EdgeType, Extra> Deref for GraphView<'_, L, D, Extra> {
    type Target = GraphInfo<L, D, Extra>;
    fn deref(&self) -> &Self::Target {
        self.info
    }
}

impl DiGraph {
    /// Borrow this directed body, or return `None` for an absent or deleted id.
    pub fn view<L: Dialect>(
        self,
        stage: &StageInfo<L>,
    ) -> Option<GraphView<'_, L, Directed, DiGraphExtra>> {
        Some(GraphView {
            stage,
            info: self.get_info(stage)?,
        })
    }
}

impl UnGraph {
    /// Borrow this undirected body, or return `None` for an absent or deleted id.
    pub fn view<L: Dialect>(
        self,
        stage: &StageInfo<L>,
    ) -> Option<GraphView<'_, L, Undirected, UnGraphExtra>> {
        Some(GraphView {
            stage,
            info: self.get_info(stage)?,
        })
    }
}

impl<'a, L: Dialect, D: EdgeType, Extra> GraphView<'a, L, D, Extra> {
    /// All operands in slot order, including captures and boundary inputs.
    /// Empty for non-nodes.
    pub fn inputs(&self, stmt: Statement) -> impl Iterator<Item = SSAValue> + '_ {
        self.is_node(stmt)
            .then(|| stmt.arguments(self.stage))
            .into_iter()
            .flatten()
            .copied()
    }

    /// Local node reads as (statement, operand index), in use-list order.
    /// Yields and reads from other bodies are excluded.
    pub fn consumers(&self, value: SSAValue) -> impl Iterator<Item = (Statement, usize)> + '_ {
        value
            .get_info(self.stage)
            .into_iter()
            .flat_map(|v| v.uses())
            .filter_map(|site| match *site {
                Use::StatementOperand { stmt, index } if self.is_node(stmt) => Some((stmt, index)),
                _ => None,
            })
    }

    fn topology(
        &self,
        edges: impl Iterator<Item = (Statement, Statement, SSAValue)>,
    ) -> Cow<'a, StableGraph<Statement, SSAValue, D>> {
        if let Some(stored) = self.info.graph() {
            return Cow::Borrowed(stored);
        }
        let mut graph = StableGraph::default();
        let indices: FxHashMap<_, _> = self
            .nodes()
            .map(|stmt| (stmt, graph.add_node(stmt)))
            .collect();
        for (a, b, value) in edges {
            graph.add_edge(indices[&a], indices[&b], value);
        }
        Cow::Owned(graph)
    }
}

impl<'a, L: Dialect> GraphView<'a, L, Directed, DiGraphExtra> {
    /// A local definition. Ports and external results have no local producer.
    pub fn producer(&self, value: SSAValue) -> Option<Statement> {
        match *value.get_info(self.stage)?.kind() {
            SSAKind::Result(stmt, _) if self.is_node(stmt) => Some(stmt),
            _ => None,
        }
    }

    /// Local producers in operand order, once per internal operand slot.
    pub fn predecessors(&self, stmt: Statement) -> impl Iterator<Item = Statement> + '_ {
        self.inputs(stmt).filter_map(|v| self.producer(v))
    }

    /// Local users of the node's declared results, once per operand slot.
    pub fn successors(&self, stmt: Statement) -> impl Iterator<Item = Statement> + '_ {
        self.is_node(stmt)
            .then(|| stmt.results(self.stage))
            .into_iter()
            .flatten()
            .flat_map(|&result| self.consumers(result.into()).map(|(user, _)| user))
    }

    /// (producer, consumer, operand value) for each internal operand slot.
    pub fn edges(&self) -> impl Iterator<Item = (Statement, Statement, SSAValue)> + '_ {
        self.nodes().flat_map(move |user| {
            user.arguments(self.stage)
                .filter_map(move |&v| Some((self.producer(v)?, user, v)))
        })
    }

    /// Borrow the stored topology or construct a temporary one, e.g. for
    /// petgraph algorithms. Temporary node indices belong to this result only.
    pub fn materialize(&self) -> Cow<'a, StableGraph<Statement, SSAValue, Directed>> {
        self.topology(self.edges())
    }
}

impl<'a, L: Dialect> GraphView<'a, L, Undirected, UnGraphExtra> {
    /// Boundary wires followed by all edge statement results, including
    /// wires with no endpoints. Capture ports are ordinary inputs.
    pub fn wires(&self) -> impl Iterator<Item = SSAValue> + '_ {
        self.edge_ports().iter().copied().map(SSAValue::from).chain(
            self.edge_statements()
                .flat_map(|stmt| stmt.results(self.stage).copied().map(SSAValue::from)),
        )
    }

    /// Whether this value denotes a wire of this body.
    pub fn is_wire(&self, value: SSAValue) -> bool {
        match value.get_info(self.stage).map(|v| *v.kind()) {
            Some(SSAKind::Result(stmt, _)) => self.member(stmt) == Some(GraphMember::Edge),
            Some(SSAKind::Port(PortParent::UnGraph(g), i)) => {
                g == self.id() && i < self.edge_count()
            }
            _ => false,
        }
    }

    /// Local (node, operand index) slots on a wire. Empty for non-wires.
    /// Both slots of a self-loop are returned. More than two endpoints are
    /// observable mid-rewrite and cause verification to fail.
    pub fn endpoints(&self, wire: SSAValue) -> impl Iterator<Item = (Statement, usize)> + '_ {
        self.is_wire(wire)
            .then(|| self.consumers(wire))
            .into_iter()
            .flatten()
    }

    /// (node, node, wire) for each wire with exactly two local endpoints.
    /// Endpoints are unordered. Use [`Self::wires`] to include open wires.
    pub fn edges(&self) -> impl Iterator<Item = (Statement, Statement, SSAValue)> + '_ {
        self.wires().filter_map(|wire| {
            let mut slots = self.consumers(wire);
            let (a, _) = slots.next()?;
            let (b, _) = slots.next()?;
            slots.next().is_none().then_some((a, b, wire))
        })
    }

    /// Borrow the stored topology or construct a temporary one. Edge
    /// statements define wires and are never themselves petgraph nodes.
    pub fn materialize(&self) -> Cow<'a, StableGraph<Statement, SSAValue, Undirected>> {
        self.topology(self.edges())
    }
}
