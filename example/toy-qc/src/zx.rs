use crate::types::QubitType;
use kirin::prelude::*;

/// Function definition whose body is an UnGraph for ZX-stage programs.
/// ZX calculus diagrams are undirected graphs: wires are edges
/// and spiders/boxes are nodes connected by those edges.
#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = QubitType)]
#[chumsky(format = "fn {:name}{sig} {body:callable}")]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ZXFunction {
    pub body: UnGraph,
    pub sig: Signature<QubitType>,
}

/// Wire edge operation — creates an edge SSAValue.
#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(edge, builders, type = QubitType)]
#[chumsky(format = "$wire -> {res:type}")]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Wire {
    pub res: ResultValue,
}

/// Z-spider node (green spider in ZX calculus).
#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = QubitType)]
#[chumsky(format = "$z_spider({angle}) {legs}")]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ZSpider {
    pub angle: f64,
    pub legs: Vec<SSAValue>,
}

/// X-spider node (red spider in ZX calculus).
#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = QubitType)]
#[chumsky(format = "$x_spider({angle}) {legs}")]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct XSpider {
    pub angle: f64,
    pub legs: Vec<SSAValue>,
}

/// Hadamard box node.
#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = QubitType)]
#[chumsky(format = "$h_box {src}, {dst}")]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct HBox {
    pub src: SSAValue,
    pub dst: SSAValue,
}

/// ZX calculus dialect language enum.
#[derive(Clone, Debug, PartialEq, Dialect, HasParser, PrettyPrint)]
#[kirin(builders, type = QubitType)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ZX {
    #[wraps]
    Wire(Wire),
    #[wraps]
    ZSpider(ZSpider),
    #[wraps]
    XSpider(XSpider),
    #[wraps]
    HBox(HBox),
    #[wraps]
    ZXFunction(ZXFunction),
}
