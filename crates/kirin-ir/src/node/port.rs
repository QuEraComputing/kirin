use crate::identifier;

use super::digraph::DiGraph;
use super::ungraph::UnGraph;

identifier! {
    /// A port declaration at the boundary of a graph body.
    struct Port
}

impl std::fmt::Display for Port {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "%{}", self.0.raw())
    }
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PortParent {
    DiGraph(DiGraph),
    UnGraph(UnGraph),
}

/// Produces DiGraph(id) instead of DiGraph(DiGraph(id))
impl std::fmt::Debug for PortParent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PortParent::DiGraph(digraph) => write!(f, "{digraph:?}"),
            PortParent::UnGraph(ungraph) => write!(f, "{ungraph:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::Id;

    #[test]
    fn test_port_display() {
        let p = Port(Id::from_raw(3));
        assert_eq!(format!("{p}"), "%3");
    }

    #[test]
    fn test_port_parent_digraph() {
        let dg = DiGraph(Id::from_raw(1));
        let parent = PortParent::DiGraph(dg);
        assert!(matches!(parent, PortParent::DiGraph(_)));
    }

    #[test]
    fn test_port_parent_ungraph() {
        let ug = UnGraph(Id::from_raw(2));
        let parent = PortParent::UnGraph(ug);
        assert!(matches!(parent, PortParent::UnGraph(_)));
    }

    #[test]
    fn test_port_parent_equality() {
        let p1 = PortParent::DiGraph(DiGraph(Id::from_raw(1)));
        let p2 = PortParent::UnGraph(UnGraph(Id::from_raw(1)));
        assert_ne!(p1, p2);
    }
}
