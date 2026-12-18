use std::collections::HashMap;
use std::convert::Infallible;

use kirin_interpreter::Callee;
use kirin_ir::{
    Block, BlockParent, Body, CFG, CompileStage, Dialect, GetInfo, HasStageInfo, StageAction,
    StageInfo, StageMeta, Statement,
};
use petgraph::{algo::toposort, graph::DiGraph};

use crate::{PurityOp, PurityRule};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Arity {
    inputs: usize,
    outputs: usize,
}

pub struct Call {
    pub callee: Callee,
    pub stage: Option<CompileStage>,
    pub arity: Arity,
}

impl Call {
    fn new(callee: Callee, stage: Option<CompileStage>, op: &impl Dialect) -> Self {
        Self {
            callee,
            stage,
            arity: Arity {
                inputs: op.arguments().count(),
                outputs: op.results().count(),
            },
        }
    }
}

pub struct BodySummary {
    pub arity: Arity,
    pub calls: Vec<Call>,
}

pub struct ReadCall(pub Statement);

impl<S, L> StageAction<S, L> for ReadCall
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect + PurityOp,
{
    type Output = Option<Call>;
    type Error = Infallible;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        let call = self.0.get_info(info).and_then(|stmt| {
            let op = stmt.definition();
            match op.purity_rule() {
                PurityRule::Call(callee, stage) => Some(Call::new(callee, stage, op)),
                _ => None,
            }
        });
        Ok(call)
    }
}

pub struct ScanBody {
    pub body: Body,
    pub assume_total_arithmetic: bool,
}

impl<S, L> StageAction<S, L> for ScanBody
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect + PurityOp,
{
    type Output = Option<BodySummary>;
    type Error = Infallible;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        Ok(BodyScan {
            info,
            assume_total_arithmetic: self.assume_total_arithmetic,
            calls: Vec::new(),
            regions: Vec::new(),
        }
        .scan(self.body))
    }
}

struct BodyScan<'a, L: Dialect> {
    info: &'a StageInfo<L>,
    assume_total_arithmetic: bool,
    calls: Vec<Call>,
    regions: Vec<Block>,
}

impl<'a, L: Dialect + PurityOp> BodyScan<'a, L> {
    fn scan(mut self, body: Body) -> Option<BodySummary> {
        let arity = match body {
            Body::Block(block) => {
                let terminator = self.block(block)?;
                if !matches!(terminator.purity_rule(), PurityRule::Return) {
                    return None;
                }
                Arity {
                    inputs: block.get_info(self.info)?.arguments().len(),
                    outputs: terminator.arguments().count(),
                }
            }
            Body::CFG(cfg) => self.cfg(cfg)?,
            Body::DiGraph(graph) => {
                let info = graph.get_info(self.info)?;
                let graph = info.graph();
                for node in toposort(graph, None).ok()? {
                    self.operation(graph[node])?;
                }
                Arity {
                    inputs: info.ports().len(),
                    outputs: info.yields().len(),
                }
            }
            Body::UnGraph(_) => return None,
        };
        while let Some(block) = self.regions.pop() {
            if !matches!(self.block(block)?.purity_rule(), PurityRule::Yield) {
                return None;
            }
        }
        Some(BodySummary {
            arity,
            calls: self.calls,
        })
    }

    fn block(&mut self, block: Block) -> Option<&'a L> {
        let terminator = block.get_info(self.info)?.terminator()?;
        for statement in block.statements(self.info) {
            self.operation(statement)?;
        }
        Some(terminator.get_info(self.info)?.definition())
    }

    fn operation(&mut self, statement: Statement) -> Option<()> {
        let op = statement.get_info(self.info)?.definition();
        match op.purity_rule() {
            PurityRule::Local => {}
            PurityRule::Arithmetic if self.assume_total_arithmetic => {}
            PurityRule::Call(callee, stage) => self.calls.push(Call::new(callee, stage, op)),
            PurityRule::Regions(blocks) => self.regions.extend(blocks),
            _ => return None,
        }
        Some(())
    }

    fn cfg(&mut self, cfg: CFG) -> Option<Arity> {
        cfg.get_info(self.info)?;
        let entry = cfg.blocks(self.info).next()?;
        let mut graph = DiGraph::<(), ()>::new();
        let mut nodes = HashMap::from([(entry, graph.add_node(()))]);
        let mut pending = vec![entry];
        let mut outputs = None;

        while let Some(block) = pending.pop() {
            let terminator = self.block(block)?;
            match terminator.purity_rule() {
                PurityRule::Return => {
                    let count = terminator.arguments().count();
                    if *outputs.get_or_insert(count) != count {
                        return None;
                    }
                }
                PurityRule::Branch => {
                    let terminator = block.terminator(self.info)?;
                    let mut targets = terminator.successors(self.info).peekable();
                    targets.peek()?;
                    for target in targets.map(|successor| successor.target()) {
                        if target.get_info(self.info)?.parent() != Some(BlockParent::CFG(cfg)) {
                            return None;
                        }
                        let source = nodes[&block];
                        let destination = *nodes.entry(target).or_insert_with(|| {
                            pending.push(target);
                            graph.add_node(())
                        });
                        graph.add_edge(source, destination, ());
                    }
                }
                _ => return None,
            }
        }

        toposort(&graph, None).ok()?;
        Some(Arity {
            inputs: entry.get_info(self.info)?.arguments().len(),
            outputs: outputs?,
        })
    }
}
