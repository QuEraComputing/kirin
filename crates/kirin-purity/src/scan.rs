use std::collections::HashMap;
use std::convert::Infallible;

use kirin_interpreter::Callee;
use kirin_ir::{
    Block, BlockParent, Body, CFG, CompileStage, Dialect, GetInfo, HasStageInfo, StageAction,
    StageInfo, StageMeta, Statement,
};
use petgraph::{algo::toposort, graph::DiGraph};

use crate::{PurityOp, PurityRule};

pub type Call = (Callee, Option<CompileStage>);
pub type Calls = Vec<Call>;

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
        let call = self
            .0
            .get_info(info)
            .and_then(|stmt| match stmt.definition().purity_rule() {
                PurityRule::Call(callee, stage) => Some((callee, stage)),
                _ => None,
            });
        Ok(call)
    }
}

pub struct ScanBody(pub Body);

impl<S, L> StageAction<S, L> for ScanBody
where
    S: StageMeta + HasStageInfo<L>,
    L: Dialect + PurityOp,
{
    type Output = Option<Calls>;
    type Error = Infallible;

    fn run(
        &mut self,
        _stage: CompileStage,
        info: &StageInfo<L>,
    ) -> Result<Self::Output, Self::Error> {
        Ok(BodyScan {
            info,
            calls: Vec::new(),
            regions: Vec::new(),
        }
        .scan(self.0))
    }
}

struct BodyScan<'a, L: Dialect> {
    info: &'a StageInfo<L>,
    calls: Calls,
    regions: Vec<Block>,
}

impl<L: Dialect + PurityOp> BodyScan<'_, L> {
    fn scan(mut self, body: Body) -> Option<Calls> {
        match body {
            Body::Block(block) => {
                if !matches!(self.block(block)?, PurityRule::Return) {
                    return None;
                }
            }
            Body::CFG(cfg) => self.cfg(cfg)?,
            Body::DiGraph(graph) => {
                let graph = graph.get_info(self.info)?.graph();
                for node in toposort(graph, None).ok()? {
                    self.operation(graph[node])?;
                }
            }
            Body::UnGraph(_) => return None,
        }
        while let Some(block) = self.regions.pop() {
            if !matches!(self.block(block)?, PurityRule::Yield) {
                return None;
            }
        }
        Some(self.calls)
    }

    fn block(&mut self, block: Block) -> Option<PurityRule> {
        let terminator = block.get_info(self.info)?.terminator()?;
        for statement in block.statements(self.info) {
            self.operation(statement)?;
        }
        Some(terminator.get_info(self.info)?.definition().purity_rule())
    }

    fn operation(&mut self, statement: Statement) -> Option<()> {
        match statement.get_info(self.info)?.definition().purity_rule() {
            PurityRule::Local => {}
            PurityRule::Call(callee, stage) => self.calls.push((callee, stage)),
            PurityRule::Regions(blocks) => self.regions.extend(blocks),
            _ => return None,
        }
        Some(())
    }

    fn cfg(&mut self, cfg: CFG) -> Option<()> {
        cfg.get_info(self.info)?;
        let entry = cfg.blocks(self.info).next()?;
        let mut graph = DiGraph::<(), ()>::new();
        let mut nodes = HashMap::from([(entry, graph.add_node(()))]);
        let mut pending = vec![entry];

        while let Some(block) = pending.pop() {
            match self.block(block)? {
                PurityRule::Return => {}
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

        toposort(&graph, None).ok().map(|_| ())
    }
}
