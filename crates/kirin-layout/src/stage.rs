use crate::Slots;
use kirin_ir::{
    Arena, BuilderSSAKind, BuilderStageInfo, Dialect, ListStorage, SSAValue, StageArenas, StageInfo,
};
use std::{collections::BTreeMap, fmt::Debug, ops::Deref};

/// A stage [`StageReport`] can scan: a finalized [`StageInfo`], or a
/// [`BuilderStageInfo`] while it is still being parsed or built. A multi-stage
/// program is measured one stage at a time.
pub trait MeasuredStage: Deref<Target = StageArenas<Self::Language>> {
    type Language: Dialect;

    /// Scans the stage's SSA arena, whose slot type differs between the two.
    fn ssa_storage(&self) -> SsaStorage;
}

impl<L: Dialect> MeasuredStage for StageInfo<L> {
    type Language = L;

    fn ssa_storage(&self) -> SsaStorage {
        SsaStorage::scan(self.ssa_arena(), self.use_storage(), Option::is_none)
    }
}

impl<L: Dialect> MeasuredStage for BuilderStageInfo<L> {
    type Language = L;

    fn ssa_storage(&self) -> SsaStorage {
        let mut storage =
            SsaStorage::scan(self.stage_ssa_arena(), self.use_storage(), Option::is_none);
        let created = SsaStorage::scan(self.new_ssa_arena(), ListStorage::default(), |info| {
            matches!(info.builder_kind(), BuilderSSAKind::Unresolved(_))
        });
        storage.unresolved += created.unresolved;
        storage.layer = Some(created.slots);
        storage
    }
}

/// SSA slots and the use lists they own.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct SsaStorage {
    /// The stage's SSA arena. In a builder stage, only the values the stage
    /// had when the builder borrowed it.
    pub slots: Slots,
    /// In a builder stage, the separate arena of values the builder created
    /// since; `None` for a finalized stage.
    pub layer: Option<Slots>,
    /// Live slots without metadata after unchecked finalization, or still
    /// unresolved placeholders in a builder stage.
    pub unresolved: usize,
    /// Use edges in live use lists, as kirin-ir reports their storage.
    pub uses: ListStorage,
}

impl SsaStorage {
    fn scan<T>(
        arena: &Arena<SSAValue, T>,
        uses: ListStorage,
        missing: impl Fn(&T) -> bool,
    ) -> Self {
        let (mut live, mut unresolved) = (0, 0);
        for slot in arena.iter() {
            live += 1;
            unresolved += usize::from(missing(slot));
        }
        Self {
            slots: Slots::with_live(arena, live),
            layer: None,
            unresolved,
            uses,
        }
    }
}

/// A snapshot of every arena a stage owns. Besides the arena slots it counts
/// the storage kirin-ir reports for SSA use lists and block predecessor lists. Other nested allocations (block arguments, signatures,
/// graph adjacency, specialization records, module and symbol tables'
/// contents) and the stage's symbol intern table are not included.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct StageReport {
    pub statements: Slots,
    pub ssa: SsaStorage,
    pub blocks: Slots,
    /// Live block predecessor lists, as kirin-ir reports their storage.
    pub predecessors: ListStorage,
    pub cfgs: Slots,
    pub digraphs: Slots,
    pub ungraphs: Slots,
    pub staged_functions: Slots,
    pub modules: Slots,
}

impl StageReport {
    pub fn measure<S: MeasuredStage>(stage: &S) -> Self {
        Self {
            statements: Slots::measure(stage.statement_arena()),
            ssa: stage.ssa_storage(),
            blocks: Slots::measure(stage.block_arena()),
            predecessors: stage.predecessor_storage(),
            cfgs: Slots::measure(stage.cfg_arena()),
            digraphs: Slots::measure(stage.digraph_arena()),
            ungraphs: Slots::measure(stage.ungraph_arena()),
            staged_functions: Slots::measure(stage.staged_function_arena()),
            modules: Slots::measure(stage.module_arena()),
        }
    }

    /// Arena slots plus the out-of-slot storage of use and predecessor lists.
    pub fn reserved_bytes(&self) -> usize {
        [
            self.statements,
            self.ssa.slots,
            self.blocks,
            self.cfgs,
            self.digraphs,
            self.ungraphs,
            self.staged_functions,
            self.modules,
        ]
        .into_iter()
        .chain(self.ssa.layer)
        .map(Slots::reserved_bytes)
        .sum::<usize>()
            + self.ssa.uses.heap_bytes
            + self.predecessors.heap_bytes
    }

    /// Counts live statements by `key`, which runs once per statement. Pass
    /// [`StageReport::variant_name`] for a breakdown that needs no classifier.
    pub fn variants<S: MeasuredStage, K: Ord>(
        stage: &S,
        mut key: impl FnMut(&S::Language) -> K,
    ) -> BTreeMap<K, usize> {
        let mut variants = BTreeMap::new();
        for stmt in stage.statement_arena().iter() {
            *variants.entry(key(stmt.definition())).or_default() += 1;
        }
        variants
    }

    /// The variant path read from a statement's `Debug` output, following
    /// wrapped variants: `Arith(Add { .. })` becomes `Arith::Add`. Only
    /// capitalized names count as variants. It stops at
    /// a wrapped value that names no variant of its own: one named like the
    /// variant around it (`Return(Return { .. })` is `Return`), `Some`/`None`,
    /// or an IR identifier such as `SSAValue(3)`, so a tuple variant holding
    /// one plain integer is not followed either. Formats the whole statement,
    /// so prefer a hand-written key on hot paths.
    pub fn variant_name(op: &impl Debug) -> String {
        let text = format!("{op:?}");
        let mut segments: Vec<&str> = Vec::new();
        let mut rest = text.as_str();
        while rest.starts_with(char::is_uppercase) {
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            let (segment, after) = rest.split_at(end);
            let inner = after.strip_prefix('(');
            if let Some(&outer) = segments.last() {
                let identifier =
                    inner
                        .and_then(|inner| inner.split_once(')'))
                        .is_some_and(|(id, _)| {
                            !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
                        });
                if segment == outer || matches!(segment, "Some" | "None") || identifier {
                    break;
                }
            }
            segments.push(segment);
            let Some(inner) = inner else {
                break;
            };
            rest = inner;
        }
        segments.join("::")
    }
}
