//! Undoing a failed builder session, or a failed part of one.
//!
//! [`StageInfo::with_builder`](crate::StageInfo::with_builder) opens a frame
//! on every arena of the stage when the session begins, and a
//! [`Savepoint`] opens another inside it. A frame remembers each arena's
//! length and the prior value of every older item the first time it is
//! written, so rolling it back costs what was done inside it.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::stage::arenas::Arenas;
use crate::{BuilderStageInfo, Dialect, StageInfo};

/// The serials handed out to threads so far, a block at a time. Each frame
/// gets a serial no other frame of any stage shares, and a clone of a stage
/// carries no frames. A [`Savepoint`] carries its frame's serial, so one
/// taken on another builder never matches a frame of this one. Derivations
/// draw the numbers they seal arenas with from the same counter.
static SERIALS_RESERVED: AtomicU64 = AtomicU64::new(0);

/// How many serials a thread reserves at once, so that opening a frame (one
/// per emitted statement when parsing) rarely touches the shared counter.
const SERIAL_BLOCK: u64 = 1 << 16;

thread_local! {
    /// The next serial this thread hands out and the end of its block.
    static SERIALS: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

/// A serial no other frame or derivation in the process has had.
pub(crate) fn next_serial() -> u64 {
    SERIALS.with(|serials| {
        let (mut next, mut end) = serials.get();
        if next == end {
            next = SERIALS_RESERVED.fetch_add(SERIAL_BLOCK, Ordering::Relaxed) + 1;
            end = next + SERIAL_BLOCK;
        }
        serials.set((next + 1, end));
        next
    })
}

impl<L: Dialect> Arenas<L> {
    pub(crate) fn begin_frame(&mut self) {
        let serial = next_serial();
        self.frames
            .push((serial, (self.name, self.stage_id, self.staged_name_policy)));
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
        let Some((_, (name, stage_id, policy))) = self.frames.pop() else {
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
    /// Close the session's frame and every frame opened inside it, undoing
    /// the session: the stage is as it was when the session began, seal
    /// included. A frame beneath the session's is not the session's to
    /// close.
    pub(crate) fn rollback_session(&mut self, session: &Savepoint) {
        while self.nodes.frames.len() >= session.depth {
            self.nodes.rollback_frame();
            self.ssas.rollback_frame();
        }
    }

    /// Close every open frame, keeping what was done in them.
    pub(crate) fn commit_frames(&mut self) {
        while !self.nodes.frames.is_empty() {
            self.nodes.commit_frame();
            self.ssas.commit_frame();
        }
    }

    /// Close the session's frame and every frame opened inside it, keeping
    /// what the session did.
    pub(crate) fn commit_session(&mut self, session: &Savepoint) {
        while self.nodes.frames.len() >= session.depth {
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
///
/// A savepoint belongs to the session that took it: once it is rolled back
/// or released, directly or with an earlier savepoint, or its session ends,
/// no builder accepts it.
#[derive(Debug, PartialEq, Eq)]
pub struct Savepoint {
    /// The number of open frames, this savepoint's included.
    depth: usize,
    /// The serial of this savepoint's frame, which no other frame in the
    /// process shares.
    serial: u64,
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
        let (serial, _) = self.nodes.frames.last().expect("a frame was just opened");
        Savepoint {
            depth: self.nodes.frames.len(),
            serial: *serial,
        }
    }

    /// Undo everything done since `savepoint`: every SSA value, statement,
    /// block, CFG, graph, staged function, module and symbol created since is
    /// gone, so the next ids are as they were, and every older item written
    /// since is restored. Savepoints taken after it are undone with it.
    /// Costs what was done since.
    ///
    /// # Hazards
    ///
    /// IR ids carry no generation, and the ids freed here are handed out
    /// again. An id obtained since `savepoint` must not be used afterwards:
    /// it names nothing, or whatever is created next in its place, and
    /// nothing reports the mix-up. Drop every id, name map or cache filled
    /// since the savepoint along with it.
    ///
    /// # Panics
    ///
    /// If `savepoint` is not open: it was closed by rolling back or releasing
    /// an earlier savepoint, or it was taken in another session or on
    /// another builder (a clone of this stage included).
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
            self.is_open(savepoint),
            "{savepoint:?} is not open in this session"
        );
    }

    /// Whether `savepoint`'s frame is open on this builder, at its depth.
    /// Constant time.
    pub(crate) fn is_open(&self, savepoint: &Savepoint) -> bool {
        savepoint
            .depth
            .checked_sub(1)
            .and_then(|index| self.nodes.frames.get(index))
            .is_some_and(|(serial, _)| *serial == savepoint.serial)
    }
}
