//! Allocation hints for construction without altering slot identities.
use super::arenas::Arenas;
use crate::Dialect;

impl<L: Dialect> Arenas<L> {
    /// Reserve space for additional staged declarations. This is only an
    /// allocation hint. Name and signature conflict checks remain unchanged.
    pub fn reserve_staged_functions(&mut self, additional: usize) {
        self.staged_functions.items.reserve(additional);
        if self.staged_functions.is_empty() {
            self.staged_names
                .get_or_insert_default()
                .reserve(additional);
        }
    }

    /// Reserve slots for additional statements in this stage.
    pub fn reserve_statements(&mut self, additional: usize) {
        self.statements.items.reserve(additional);
    }

    /// Reserve slots for additional blocks in this stage.
    pub fn reserve_blocks(&mut self, additional: usize) {
        self.blocks.items.reserve(additional);
    }

    /// Reserve slots for additional directed graphs in this stage.
    pub fn reserve_digraphs(&mut self, additional: usize) {
        self.digraphs.items.reserve(additional);
    }
}
