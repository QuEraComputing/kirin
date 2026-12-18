use super::{Edge, Mode, common};
use common::{BuilderDialect as Op, make_compute, make_split, make_wire};
use kirin_ir::{Body, BuilderStageInfo, GetInfo, Rewriter, SSAValue, StageInfo, Statement};
use petgraph::{
    EdgeType,
    stable_graph::StableGraph,
    visit::{EdgeRef, IntoEdgeReferences},
};
use std::hint::black_box;

pub(super) struct Fixture {
    body: Body,
    nodes: Vec<Statement>,
    values: Vec<SSAValue>,
    spare: SSAValue,
}

impl Fixture {
    pub(super) fn chain(b: &mut BuilderStageInfo<Op>, n: usize, retain: bool) -> Self {
        let (source, first, spare) = make_split(b);
        let mut nodes = vec![source];
        let mut values = vec![first];
        for i in 0..n {
            let (stmt, result) = make_compute(b, values[i]);
            nodes.push(stmt);
            values.push(result);
        }
        let builder = nodes
            .iter()
            .fold(b.digraph(), |g, &s| g.node(s))
            .yield_value(values[n]);
        let g = if retain {
            builder
        } else {
            builder.without_topology()
        }
        .new();
        Self {
            body: g.into(),
            nodes,
            values,
            spare,
        }
    }

    pub(super) fn ring(b: &mut BuilderStageInfo<Op>, n: usize, retain: bool) -> Self {
        let (edges, values): (Vec<_>, Vec<_>) = (0..n).map(|_| make_wire(b)).unzip();
        let (extra, spare) = make_wire(b);
        let nodes: Vec<_> = (0..n)
            .map(|i| {
                b.statement()
                    .definition(Op::Gate(values[i], values[(i + 1) % n]))
                    .new()
            })
            .collect();
        let builder = edges
            .into_iter()
            .fold(b.ungraph().edge(extra), |g, s| g.edge(s));
        let builder = nodes.iter().fold(builder, |g, &s| g.node(s));
        let g = if retain {
            builder
        } else {
            builder.without_topology()
        }
        .new();
        Self {
            body: g.into(),
            nodes,
            values,
            spare,
        }
    }

    pub(super) fn edit(&self, stage: &mut StageInfo<Op>) {
        let mut rw = Rewriter::new(stage);
        let start = usize::from(matches!(self.body, Body::DiGraph(_)));
        for &node in self.nodes[start..].iter().step_by(4) {
            let original = rw.replace_operand(node, 0, self.spare).unwrap();
            rw.replace_operand(node, 0, original).unwrap();
        }
        black_box(rw.events());
    }

    pub(super) fn scan(&self, stage: &StageInfo<Op>, mode: Mode, output: &mut Vec<Edge>) {
        match self.body {
            Body::DiGraph(g) => match mode {
                Mode::Stored => read(g.expect_info(stage).graph().unwrap(), output),
                Mode::StoredView | Mode::OmittedView => {
                    output.extend(g.view(stage).unwrap().edges())
                }
                Mode::Borrowed | Mode::Temporary => {
                    read(&g.view(stage).unwrap().materialize(), output)
                }
            },
            Body::UnGraph(g) => match mode {
                Mode::Stored => read(g.expect_info(stage).graph().unwrap(), output),
                Mode::StoredView | Mode::OmittedView => {
                    output.extend(g.view(stage).unwrap().edges())
                }
                Mode::Borrowed | Mode::Temporary => {
                    read(&g.view(stage).unwrap().materialize(), output)
                }
            },
            _ => unreachable!(),
        }
    }

    // Independent of traversal, member maps and use lists. Each edit was undone.
    pub(super) fn check(&self, n: usize, output: &mut [Edge]) {
        let mut expected = Vec::with_capacity(n);
        for i in 0..n {
            expected.push(match self.body {
                Body::DiGraph(_) => (self.nodes[i], self.nodes[i + 1], self.values[i]),
                Body::UnGraph(_) => (
                    self.nodes[i],
                    self.nodes[(i + 1) % n],
                    self.values[(i + 1) % n],
                ),
                _ => unreachable!(),
            });
        }
        for edges in [&mut expected[..], &mut *output] {
            if matches!(self.body, Body::UnGraph(_)) {
                for (a, b, _) in &mut *edges {
                    if a > b {
                        std::mem::swap(a, b);
                    }
                }
            }
            edges.sort_unstable();
        }
        assert_eq!(expected, output);
    }
}

fn read<D: EdgeType>(graph: &StableGraph<Statement, SSAValue, D>, output: &mut Vec<Edge>) {
    output.extend(
        graph
            .edge_references()
            .map(|edge| (graph[edge.source()], graph[edge.target()], *edge.weight())),
    );
}
