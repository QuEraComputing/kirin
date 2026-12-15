//! Discarding what part of a session created, so an attempt that failed half
//! way leaves no item naming something it never finished.

use crate::arena::{Arena, Id, Identifier};
use crate::{BuilderStageInfo, Dialect, SSAValue};

/// Where each arena a builder allocates IR nodes in ended when the
/// checkpoint was taken. See [`BuilderStageInfo::checkpoint`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    ssas: usize,
    statements: usize,
    blocks: usize,
    cfgs: usize,
    digraphs: usize,
    ungraphs: usize,
}

impl<I: Identifier, T> Arena<I, T> {
    /// Tombstone every live item allocated from `mark` on. Costs the number
    /// of those slots.
    fn delete_since(&mut self, mark: usize) {
        for raw in mark..self.len() {
            let _ = self.delete(I::from(Id(raw)));
        }
    }
}

impl<L: Dialect> BuilderStageInfo<L> {
    /// Mark where this builder's SSA values, statements, blocks, CFGs and
    /// graphs end, so [`discard_since`](Self::discard_since) can remove what
    /// is created after it.
    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            ssas: Id::from(self.next_ssa_id()).raw(),
            statements: self.nodes.statements.len(),
            blocks: self.nodes.blocks.len(),
            cfgs: self.nodes.cfgs.len(),
            digraphs: self.nodes.digraphs.len(),
            ungraphs: self.nodes.ungraphs.len(),
        }
    }

    /// Tombstone every SSA value, statement, block, CFG and graph created
    /// since `checkpoint`, so none of them is checked, derived or reachable,
    /// and ids stay as they were. Costs the number of items created since.
    ///
    /// Use it to drop an attempt that failed part way, such as an emission
    /// whose statement reads a forward reference that was never defined:
    /// left in place, that statement holds a reference to a value that fails
    /// the end-of-session check, and every later session on the stage would
    /// report it.
    ///
    /// Only allocations are undone. An older item the attempt changed keeps
    /// its change, and one it pointed at a discarded item is left dangling.
    /// Staged functions, specializations, modules and interned symbols are
    /// kept.
    pub fn discard_since(&mut self, checkpoint: Checkpoint) {
        let Checkpoint {
            ssas,
            statements,
            blocks,
            cfgs,
            digraphs,
            ungraphs,
        } = checkpoint;
        let end = Id::from(self.next_ssa_id()).raw();
        for raw in ssas..end {
            let _ = self.ssas.delete(SSAValue::from(Id(raw)));
        }
        self.nodes.statements.delete_since(statements);
        self.nodes.blocks.delete_since(blocks);
        self.nodes.cfgs.delete_since(cfgs);
        self.nodes.digraphs.delete_since(digraphs);
        self.nodes.ungraphs.delete_since(ungraphs);
    }
}
