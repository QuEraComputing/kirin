//! Creating bodies owned by nothing.

use crate::arena::GetInfoMut;
use crate::node::CFGInfo;
use crate::node::linked_list::LinkedList;
use crate::{
    Block, Body, CFG, DiGraph, DiGraphInfo, Dialect, Port, PortParent, Rewriter, SSAInfo, SSAKind,
    UnGraph, UnGraphInfo,
};

impl<L: Dialect> Rewriter<'_, L> {
    /// Create an empty block with arguments of `arg_types`, owned by nothing.
    ///
    /// The block is meant to become a statement's body, such as a branch of
    /// an `scf.if`. Add statements to it like any block, starting with its
    /// terminator ([`InsertionPoint::Terminator`](crate::InsertionPoint::Terminator)).
    /// Then name the block in the definition of a new statement
    /// ([`Rewriter::create`]) or of a replacement
    /// ([`Rewriter::replace_statement`]); that statement becomes its parent.
    ///
    /// Its statements count as uses of the values they read as soon as they
    /// are added, even while the block is owned by nothing: such a value
    /// cannot be erased while they read it. [`Rewriter::erase_body`] discards
    /// the block early.
    ///
    /// A block no statement owns by the time [`Rewriter::into_events`] is
    /// called is tombstoned together with everything it holds, recording
    /// [`MutationEvent::ErasedStatement`](crate::MutationEvent::ErasedStatement)
    /// for each statement. A `Rewriter` dropped without `into_events`
    /// tombstones it too, but records nothing anyone can read. After a panic
    /// it is left for inspection instead.
    /// Unlike [`Rewriter::erase_body`], this cleanup does not check that
    /// nothing outside still refers to the block: a branch to it, or a use of
    /// a value it defines, is left dangling. When a pass run by
    /// [`Program::run_pass`](crate::Program::run_pass) succeeds,
    /// [`verify_derived`](crate::verify_derived) then finds it and the stage is
    /// quarantined. When the pass fails, or the `Rewriter` is used directly,
    /// nothing reports it.
    ///
    /// Records no event: a block owned by nothing is not part of the IR yet.
    /// The statement that adopts it records
    /// [`MutationEvent::CreatedStatement`](crate::MutationEvent::CreatedStatement)
    /// or [`MutationEvent::ChangedBodyNesting`](crate::MutationEvent::ChangedBodyNesting).
    /// Edits inside it record their usual events.
    pub fn new_block(&mut self, arg_types: impl IntoIterator<Item = L::Type>) -> Block {
        let block = self.alloc_block(None, arg_types);
        self.unowned_bodies.insert(Body::Block(block));
        block
    }

    /// Create an empty CFG, owned by nothing.
    ///
    /// The CFG is meant to become a statement's body, such as a lambda's.
    /// Create its blocks with [`Rewriter::append_block`],
    /// [`Rewriter::insert_block_before`] or [`Rewriter::insert_block_after`],
    /// which link them into its block list ([`Rewriter::new_block`] blocks
    /// cannot be moved into a CFG), and fill them. Then name the CFG in the
    /// definition of a new statement ([`Rewriter::create`]) or of a
    /// replacement ([`Rewriter::replace_statement`]); that statement becomes
    /// its parent.
    ///
    /// The rest is as for a [`Rewriter::new_block`] block. Its statements
    /// count as uses of the values they read as soon as they are added, even
    /// while the CFG is owned by nothing; [`Rewriter::erase_body`] discards
    /// it early. A CFG no statement owns when the rewrite ends is tombstoned
    /// together with everything it holds, recording the erasure of its
    /// statements, unless a panic came first, without the checks
    /// [`Rewriter::erase_body`] makes.
    ///
    /// Records no event: a CFG owned by nothing is not part of the IR yet.
    /// The statement that adopts it records
    /// [`MutationEvent::CreatedStatement`](crate::MutationEvent::CreatedStatement)
    /// or [`MutationEvent::ChangedBodyNesting`](crate::MutationEvent::ChangedBodyNesting).
    /// Edits inside it record their usual events.
    pub fn new_cfg(&mut self) -> CFG {
        let cfg = self.alloc_cfg();
        self.unowned_bodies.insert(Body::CFG(cfg));
        cfg
    }

    /// Create an empty `DiGraph` owned by nothing, with edge ports of
    /// `edge_port_types` followed by capture ports of `capture_types`.
    ///
    /// The graph is meant to become a statement's body. It has no name and no
    /// yields. Read its ports with [`edge_ports`](crate::GraphInfo::edge_ports)
    /// and [`capture_ports`](crate::GraphInfo::capture_ports), add nodes with
    /// [`Rewriter::create`] at
    /// [`InsertionPoint::DiGraph`](crate::InsertionPoint::DiGraph), and give it
    /// its yields with [`Rewriter::set_yields`]. Then name the graph in the
    /// definition of a new statement ([`Rewriter::create`]) or of a
    /// replacement ([`Rewriter::replace_statement`]); that statement becomes
    /// its parent.
    ///
    /// The rest is as for a [`Rewriter::new_block`] block. Its nodes count as
    /// uses of the values they read as soon as they are added, even while the
    /// graph is owned by nothing; [`Rewriter::erase_body`] discards it early.
    /// A graph no statement owns when the rewrite ends is tombstoned together
    /// with everything it holds, recording the erasure of its statements,
    /// unless a panic came first, without the checks [`Rewriter::erase_body`]
    /// makes.
    ///
    /// Records no event: a graph owned by nothing is not part of the IR yet.
    /// The statement that adopts it records
    /// [`MutationEvent::CreatedStatement`](crate::MutationEvent::CreatedStatement)
    /// or [`MutationEvent::ChangedBodyNesting`](crate::MutationEvent::ChangedBodyNesting).
    /// Edits inside it record their usual events.
    pub fn new_digraph(
        &mut self,
        edge_port_types: impl IntoIterator<Item = L::Type>,
        capture_types: impl IntoIterator<Item = L::Type>,
    ) -> DiGraph {
        let graph = self.alloc_digraph(edge_port_types, capture_types);
        self.unowned_bodies.insert(Body::DiGraph(graph));
        graph
    }

    /// Create an empty `UnGraph` owned by nothing, with edge ports of
    /// `edge_port_types` followed by capture ports of `capture_types`.
    ///
    /// The graph is meant to become a statement's body. Read its ports with
    /// [`edge_ports`](crate::GraphInfo::edge_ports) and
    /// [`capture_ports`](crate::GraphInfo::capture_ports), and add nodes and
    /// edge statements with [`Rewriter::create`] at
    /// [`InsertionPoint::UnGraph`](crate::InsertionPoint::UnGraph). Then name
    /// the graph in the definition of a new statement ([`Rewriter::create`])
    /// or of a replacement ([`Rewriter::replace_statement`]); that statement
    /// becomes its parent. The graph has no name.
    ///
    /// The rest is as for [`Rewriter::new_digraph`]: its members count as uses
    /// as soon as they are added, [`Rewriter::erase_body`] discards it early,
    /// a graph no statement owns is tombstoned when the rewrite ends, and
    /// creating it records no event.
    pub fn new_ungraph(
        &mut self,
        edge_port_types: impl IntoIterator<Item = L::Type>,
        capture_types: impl IntoIterator<Item = L::Type>,
    ) -> UnGraph {
        let graph = self.alloc_ungraph(edge_port_types, capture_types);
        self.unowned_bodies.insert(Body::UnGraph(graph));
        graph
    }

    /// Allocate an empty CFG with no parent. Callers track what owns it.
    pub(in crate::rewrite) fn alloc_cfg(&mut self) -> CFG {
        self.stage.nodes.cfgs.alloc_with_id(|id| {
            CFGInfo::builder()
                .id(id)
                .blocks(LinkedList::default())
                .new()
        })
    }

    /// Allocate an empty `DiGraph` with no parent, name, members or yields,
    /// with edge ports of `edge_port_types` followed by capture ports of
    /// `capture_types`. Callers track what owns it.
    pub(in crate::rewrite) fn alloc_digraph(
        &mut self,
        edge_port_types: impl IntoIterator<Item = L::Type>,
        capture_types: impl IntoIterator<Item = L::Type>,
    ) -> DiGraph {
        let graph =
            self.stage.nodes.digraphs.alloc_with_id(|id| {
                DiGraphInfo::from_parts(id, None, None, Vec::new(), 0, Vec::new())
            });
        let (ports, edge_count) =
            self.alloc_ports(PortParent::DiGraph(graph), edge_port_types, capture_types);
        if let Some(info) = graph.get_info_mut(self.stage) {
            info.ports = ports;
            info.edge_count = edge_count;
        }
        graph
    }

    /// Allocate an empty `UnGraph` with no parent, name or members, with edge
    /// ports of `edge_port_types` followed by capture ports of
    /// `capture_types`. Callers track what owns it.
    pub(in crate::rewrite) fn alloc_ungraph(
        &mut self,
        edge_port_types: impl IntoIterator<Item = L::Type>,
        capture_types: impl IntoIterator<Item = L::Type>,
    ) -> UnGraph {
        let graph = self
            .stage
            .nodes
            .ungraphs
            .alloc_with_id(|id| UnGraphInfo::from_parts(id, None, None, Vec::new(), 0));
        let (ports, edge_count) =
            self.alloc_ports(PortParent::UnGraph(graph), edge_port_types, capture_types);
        if let Some(info) = graph.get_info_mut(self.stage) {
            info.ports = ports;
            info.edge_count = edge_count;
        }
        graph
    }

    /// Allocate the ports of a graph `parent`: edge ports of `edge_port_types`
    /// followed by capture ports of `capture_types`, indexed in that order.
    /// Returns the ports and the number of edge ports.
    fn alloc_ports(
        &mut self,
        parent: PortParent,
        edge_port_types: impl IntoIterator<Item = L::Type>,
        capture_types: impl IntoIterator<Item = L::Type>,
    ) -> (Vec<Port>, usize) {
        let mut ports: Vec<Port> = Vec::new();
        let mut edge_count = 0;
        let types = edge_port_types
            .into_iter()
            .map(|ty| (ty, true))
            .chain(capture_types.into_iter().map(|ty| (ty, false)));
        for (index, (ty, is_edge)) in types.enumerate() {
            let port = self
                .stage
                .ssas
                .alloc_with_id(|id| Some(SSAInfo::new(id, None, ty, SSAKind::Port(parent, index))));
            ports.push(port.into());
            edge_count += usize::from(is_edge);
        }
        (ports, edge_count)
    }
}
