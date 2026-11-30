use rustc_hash::FxHashSet;

use crate::arena::{GetInfo, GetInfoMut};
use crate::rewrite::bodies::bodies_of;
use crate::{Body, DiGraph, DiGraphInfo, Dialect, SSAValue, Statement, Use};

use crate::rewrite::rewriter::{MutationEvent, RewriteError, Rewriter, add_use, remove_use};

/// Erasing and tombstoning `DiGraph` members, and editing yields.
impl<'a, L: Dialect> Rewriter<'a, L> {
    /// The `DiGraph` arm of [`Rewriter::erase_statement`]: `stmt` is a live
    /// member of `graph`.
    pub(in crate::rewrite) fn erase_digraph_member(
        &mut self,
        stmt: Statement,
        graph: DiGraph,
    ) -> Result<(), RewriteError> {
        self.ensure_results_unused(stmt)?;

        // Its results are unused, so it has no outgoing edges; removing the
        // node drops exactly the edges from its operands.
        if let Some(info) = graph.get_info_mut(self.stage) {
            info.remove_node(stmt);
        }
        self.tombstone_statement(stmt, None);

        self.events
            .push(MutationEvent::ChangedDiGraphTopology { graph });
        Ok(())
    }

    /// Erase the members `stmts` of `graph` at once, as
    /// [`Rewriter::erase_statement`] would one by one, in O(the graph's
    /// members) plus the erased statements' operands and edges. The other
    /// members keep their order. A statement listed twice is erased once.
    ///
    /// The results of the erased statements may be used only by one
    /// another's operands, so a dead chain goes in one call: in `%b = x %a`,
    /// `%a` and `%b` can be erased together, but `%a` alone cannot.
    ///
    /// Rejects, leaving the stage untouched, if `graph` is unknown
    /// ([`RewriteError::UnknownDiGraph`]), a statement is not a live member
    /// of it ([`RewriteError::NotDiGraphMember`]), or a result is used
    /// elsewhere, by a yield or another statement
    /// ([`RewriteError::StatementResultsInUse`]), or a surviving block
    /// branches to a block nested at any depth in an erased statement
    /// ([`RewriteError::BlockHasPredecessors`]). Records
    /// [`MutationEvent::ErasedStatement`] for each statement, then one
    /// [`MutationEvent::ChangedDiGraphTopology`]; nothing for an empty list.
    pub fn erase_digraph_members(
        &mut self,
        graph: DiGraph,
        stmts: &[Statement],
    ) -> Result<(), RewriteError> {
        let info = self.live_digraph(graph)?;
        let mut erased = FxHashSet::default();
        for &stmt in stmts {
            if stmt.get_info(self.stage).is_none() || info.node_idx_of(stmt).is_none() {
                return Err(RewriteError::NotDiGraphMember { stmt, graph });
            }
            erased.insert(stmt);
        }
        // A use from inside the set: an operand of an erased statement.
        let is_erased_operand = |site: &Use| match *site {
            Use::StatementOperand { stmt: user, .. } => erased.contains(&user),
            Use::DiGraphYield { .. } => false,
        };
        // Reject a statement whose results are used outside the set. Runs
        // after the set is built: a user may come after its producer in
        // `stmts`.
        for &stmt in stmts {
            let mut uses = stmt
                .expect_info(self.stage)
                .definition
                .results()
                .filter_map(|&result| SSAValue::from(result).get_info(self.stage))
                .flat_map(|value| value.uses());
            if !uses.all(is_erased_operand) {
                return Err(RewriteError::StatementResultsInUse(stmt));
            }
        }
        if erased.is_empty() {
            return Ok(());
        }
        // As `erase_statement` checks for one member; edges between the
        // erased statements' bodies are fine.
        let bodies: Vec<Body> = erased
            .iter()
            .flat_map(|&stmt| bodies_of(&stmt.expect_info(self.stage).definition))
            .collect();
        self.check_no_outside_predecessors_within(bodies, None)?;

        graph
            .get_info_mut(self.stage)
            .expect("graph is live in this stage")
            .remove_nodes(&erased);
        for &stmt in stmts {
            // A statement listed twice is already erased.
            if stmt.get_info(self.stage).is_some() {
                self.tombstone_statement(stmt, None);
            }
        }

        self.events
            .push(MutationEvent::ChangedDiGraphTopology { graph });
        Ok(())
    }

    /// Tombstone `graph` with everything in it: its members (recursing into
    /// their nested bodies) with their uses and results, the uses held by its
    /// yields, and its ports. The graph's own topology is left as is.
    pub(in crate::rewrite) fn tombstone_digraph(&mut self, graph: DiGraph) {
        let Ok(info) = self.live_digraph(graph) else {
            return;
        };
        let members: Vec<Statement> = info.members().map(|(stmt, _)| stmt).collect();
        let yields: Vec<SSAValue> = info.yields().to_vec();
        let ports: Vec<SSAValue> = info.ports().iter().map(|&port| port.into()).collect();

        for (index, value) in yields.into_iter().enumerate() {
            remove_use(self.stage, value, Use::DiGraphYield { graph, index });
        }
        for member in members {
            self.tombstone_statement(member, None);
        }
        for port in ports {
            let _ = self.stage.ssas.delete(port);
        }
        let _ = self.stage.nodes.digraphs.delete(graph);
    }

    /// Rewrite the `index`-th yield of `graph` to `value`, returning the
    /// previous value.
    ///
    /// Maintains the def-use index: the yield use moves from the previous
    /// value's [`SSAInfo::uses`](crate::SSAInfo) to `value`'s. Yields are not
    /// petgraph edges, so the topology is unchanged. Writing the value already
    /// in the slot is a no-op and records no event.
    ///
    /// Rejects, leaving the stage untouched, if `value` or `graph` is unknown
    /// or `index` is out of range. Records
    /// [`MutationEvent::ChangedDiGraphYields`].
    pub fn replace_yield(
        &mut self,
        graph: DiGraph,
        index: usize,
        value: impl Into<SSAValue>,
    ) -> Result<SSAValue, RewriteError> {
        let value: SSAValue = value.into();
        if value.get_info(self.stage).is_none() {
            return Err(RewriteError::UnknownValue(value));
        }
        let old = *self
            .live_digraph(graph)?
            .yields()
            .get(index)
            .ok_or(RewriteError::YieldIndexOutOfRange { graph, index })?;
        if old == value {
            return Ok(old);
        }

        graph
            .get_info_mut(self.stage)
            .expect("graph is live in this stage")
            .yields_mut()[index] = value;
        let site = Use::DiGraphYield { graph, index };
        remove_use(self.stage, old, site);
        add_use(self.stage, value, site);

        self.events
            .push(MutationEvent::ChangedDiGraphYields { graph });
        Ok(old)
    }

    /// Set the yield list of `graph` to `values`.
    ///
    /// A [`Rewriter::new_digraph`] graph starts with no yields; this gives it
    /// its yields. It can also change how many values a graph yields.
    /// [`Rewriter::replace_yield`] rewrites one slot of the current list. The
    /// owning statement's results are not changed: keeping them in step with
    /// the yields is the caller's responsibility.
    ///
    /// Maintains the def-use index: each old yield use is removed and each
    /// new one added. Yields are not petgraph edges, so the topology is
    /// unchanged. Setting the list already there is a no-op and records no
    /// event.
    ///
    /// Rejects, leaving the stage untouched, if `graph` or one of `values` is
    /// unknown. Records [`MutationEvent::ChangedDiGraphYields`].
    pub fn set_yields(
        &mut self,
        graph: DiGraph,
        values: impl IntoIterator<Item = impl Into<SSAValue>>,
    ) -> Result<(), RewriteError> {
        let values: Vec<SSAValue> = values.into_iter().map(Into::into).collect();
        if let Some(&value) = values
            .iter()
            .find(|value| value.get_info(self.stage).is_none())
        {
            return Err(RewriteError::UnknownValue(value));
        }
        let old = self.live_digraph(graph)?.yields().to_vec();
        if old == values {
            return Ok(());
        }

        for (index, &value) in old.iter().enumerate() {
            remove_use(self.stage, value, Use::DiGraphYield { graph, index });
        }
        for (index, &value) in values.iter().enumerate() {
            add_use(self.stage, value, Use::DiGraphYield { graph, index });
        }
        graph
            .get_info_mut(self.stage)
            .expect("graph is live in this stage")
            .set_yields(values);

        self.events
            .push(MutationEvent::ChangedDiGraphYields { graph });
        Ok(())
    }

    /// The live `DiGraph` `graph`, or [`RewriteError::UnknownDiGraph`] for a
    /// deleted or unknown id.
    pub(in crate::rewrite) fn live_digraph(
        &self,
        graph: DiGraph,
    ) -> Result<&DiGraphInfo<L>, RewriteError> {
        graph
            .get_info(self.stage)
            .map(|item| &**item)
            .ok_or(RewriteError::UnknownDiGraph(graph))
    }
}
