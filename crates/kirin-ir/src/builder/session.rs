//! Undoing a failed builder session, or a failed part of one.
//!
//! [`StageInfo::with_builder`](crate::StageInfo::with_builder) opens a frame
//! on every arena of the stage when the session begins, and a
//! [`Savepoint`] opens another inside it. A frame remembers each arena's
//! length and the prior value of every older item the first time it is
//! written, so rolling it back costs what was done inside it.

use crate::stage::arenas::Arenas;
use crate::{BuilderStageInfo, Dialect, StageInfo};

impl<L: Dialect> Arenas<L> {
    pub(crate) fn begin_frame(&mut self) {
        self.frames
            .push((self.name, self.stage_id, self.staged_name_policy));
        self.staged_functions.begin_frame();
        self.cfgs.begin_frame();
        self.blocks.begin_frame();
        self.statements.begin_frame();
        self.digraphs.begin_frame();
        self.ungraphs.begin_frame();
        self.modules.begin_frame();
        self.symbols.begin_frame();
    }

    pub(crate) fn rollback_frame(&mut self) {
        let Some((name, stage_id, policy)) = self.frames.pop() else {
            return;
        };
        self.name = name;
        self.stage_id = stage_id;
        self.staged_name_policy = policy;
        self.staged_functions.rollback_frame();
        self.cfgs.rollback_frame();
        self.blocks.rollback_frame();
        self.statements.rollback_frame();
        self.digraphs.rollback_frame();
        self.ungraphs.rollback_frame();
        self.modules.rollback_frame();
        self.symbols.rollback_frame();
    }

    pub(crate) fn commit_frame(&mut self) {
        if self.frames.pop().is_none() {
            return;
        }
        self.staged_functions.commit_frame();
        self.cfgs.commit_frame();
        self.blocks.commit_frame();
        self.statements.commit_frame();
        self.digraphs.commit_frame();
        self.ungraphs.commit_frame();
        self.modules.commit_frame();
        self.symbols.commit_frame();
    }
}

impl<L: Dialect> StageInfo<L> {
    /// Close every open frame, undoing the session: the stage is as it was
    /// when the outermost frame began, seal included.
    pub(crate) fn rollback_session(&mut self) {
        while !self.nodes.frames.is_empty() {
            self.nodes.rollback_frame();
            self.ssas.rollback_frame();
        }
    }

    /// Close every open frame, keeping what the session did.
    pub(crate) fn commit_session(&mut self) {
        while !self.nodes.frames.is_empty() {
            self.nodes.commit_frame();
            self.ssas.commit_frame();
        }
    }
}

/// A point in a builder's history that [`BuilderStageInfo::rollback_to`] can
/// return to. Pass it to [`rollback_to`](BuilderStageInfo::rollback_to) or
/// [`release`](BuilderStageInfo::release); until then the builder records the
/// prior value of every older item it writes.
#[must_use = "roll back to the savepoint or release it"]
#[derive(Debug, PartialEq, Eq)]
pub struct Savepoint {
    /// The number of open frames, this savepoint's included.
    depth: usize,
}

impl<L: Dialect> BuilderStageInfo<L> {
    pub(crate) fn begin_frame(&mut self) {
        self.nodes.begin_frame();
        self.ssas.begin_frame();
    }

    fn rollback_frame(&mut self) {
        self.nodes.rollback_frame();
        self.ssas.rollback_frame();
    }

    fn commit_frame(&mut self) {
        self.nodes.commit_frame();
        self.ssas.commit_frame();
    }

    /// Mark the builder's current state, so a part of a session that fails
    /// can be undone with [`rollback_to`](Self::rollback_to) while the rest
    /// of the session goes on.
    pub fn savepoint(&mut self) -> Savepoint {
        self.begin_frame();
        Savepoint {
            depth: self.nodes.frames.len(),
        }
    }

    /// Undo everything done since `savepoint`: every SSA value, statement,
    /// block, CFG, graph, staged function, module and symbol created since is
    /// gone, so the next ids are as they were, and every older item written
    /// since is restored. Savepoints taken after it are undone with it.
    /// Costs what was done since.
    ///
    /// # Panics
    ///
    /// If a savepoint taken before `savepoint` was already rolled back or
    /// released.
    pub fn rollback_to(&mut self, savepoint: Savepoint) {
        self.assert_open(&savepoint);
        while self.nodes.frames.len() >= savepoint.depth {
            self.rollback_frame();
        }
    }

    /// Keep everything done since `savepoint`, and stop recording for it.
    /// A savepoint or session it sits in can still undo it.
    ///
    /// # Panics
    ///
    /// As [`rollback_to`](Self::rollback_to).
    pub fn release(&mut self, savepoint: Savepoint) {
        self.assert_open(&savepoint);
        while self.nodes.frames.len() >= savepoint.depth {
            self.commit_frame();
        }
    }

    fn assert_open(&self, savepoint: &Savepoint) {
        assert!(
            self.nodes.frames.len() >= savepoint.depth,
            "{savepoint:?} was closed with an earlier savepoint"
        );
    }
}
