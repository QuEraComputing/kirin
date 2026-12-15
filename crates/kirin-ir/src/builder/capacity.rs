//! Allocation hints for bulk construction.
use super::BuilderStageInfo;
use crate::Dialect;

/// How many more of each item a construction session expects to add.
///
/// Pass it to [`BuilderStageInfo::reserve`]; fields left at their default
/// reserve nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StageCapacity {
    pub staged_functions: usize,
    pub statements: usize,
    pub ssas: usize,
    pub blocks: usize,
    pub cfgs: usize,
    pub digraphs: usize,
    pub ungraphs: usize,
    /// Distinct names added to the stage's symbol table.
    pub symbols: usize,
}

impl<L: Dialect> BuilderStageInfo<L> {
    /// Reserve room for `additional` more items. This is only an allocation
    /// hint: it creates, renumbers, and invalidates nothing, and conflict
    /// checks are unchanged.
    pub fn reserve(&mut self, additional: StageCapacity) {
        let StageCapacity {
            staged_functions,
            statements,
            ssas,
            blocks,
            cfgs,
            digraphs,
            ungraphs,
            symbols,
        } = additional;
        let nodes = &mut self.nodes;
        nodes.staged_functions.reserve(staged_functions);
        nodes.statements.items.reserve(statements);
        self.ssas.items.reserve(ssas);
        nodes.blocks.items.reserve(blocks);
        nodes.cfgs.items.reserve(cfgs);
        nodes.digraphs.items.reserve(digraphs);
        nodes.ungraphs.items.reserve(ungraphs);
        nodes.symbols.reserve(symbols);
    }
}
