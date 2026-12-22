//! Dependency order for directed graph bodies.
use petgraph::algo::{Cycle, toposort};
use petgraph::stable_graph::{NodeIndex, StableDiGraph};
use petgraph::visit::{EdgeRef, IntoEdgeReferences};

/// Keep the stored order whenever possible. StableGraph iterates live node
/// weights by increasing index, even when removals leave holes. Every edge
/// must point strictly forward for that order to be topological.
pub(super) fn digraph<N: Copy, E>(graph: &StableDiGraph<N, E>) -> Result<Vec<N>, Cycle<NodeIndex>> {
    if graph
        .edge_references()
        .all(|edge| edge.source() < edge.target())
    {
        return Ok(graph.node_weights().copied().collect());
    }
    let order = toposort(graph, None)?;
    Ok(order.into_iter().map(|node| graph[node]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_producers_keep_stored_order_even_with_holes() {
        let mut graph = StableDiGraph::default();
        let a = graph.add_node("prepare");
        let unused = graph.add_node("unused");
        let b = graph.add_node("mark");
        let out = graph.add_node("observe");
        graph.add_edge(a, out, ());
        graph.add_edge(b, out, ());
        graph.remove_node(unused);
        assert_eq!(digraph(&graph).unwrap(), ["prepare", "mark", "observe"]);
    }

    #[test]
    fn backward_dependencies_require_sorting_and_cycles_still_fail() {
        let mut graph = StableDiGraph::default();
        let a = graph.add_node("use");
        let b = graph.add_node("define");
        graph.add_edge(b, a, ());
        assert_eq!(digraph(&graph).unwrap(), ["define", "use"]);
        let edge = graph.add_edge(a, b, ());
        assert!(digraph(&graph).is_err());
        graph.remove_edge(edge);
        graph.add_edge(a, a, ());
        assert!(digraph(&graph).is_err());
    }
}
