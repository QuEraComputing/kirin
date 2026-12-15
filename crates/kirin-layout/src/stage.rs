use crate::{Slots, Spills};
use kirin_ir::{
    Arena, Block, BuilderSSAKind, BuilderStageInfo, Dialect, SSAValue, StageArenas, StageInfo, Use,
};
use smallvec::SmallVec;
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
        SsaStorage::scan(self.ssa_arena(), |slot| match slot {
            Some(info) => (false, Some(info.uses())),
            None => (true, None),
        })
    }
}

impl<L: Dialect> MeasuredStage for BuilderStageInfo<L> {
    type Language = L;

    fn ssa_storage(&self) -> SsaStorage {
        SsaStorage::scan(self.ssa_arena(), |info| {
            let unresolved = matches!(info.builder_kind(), BuilderSSAKind::Unresolved(_));
            (unresolved, Some(info.uses()))
        })
    }
}

/// SSA slots and the use lists they own.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct SsaStorage {
    pub slots: Slots,
    /// Live slots without metadata after unchecked finalization, or still
    /// unresolved placeholders in a builder stage.
    pub unresolved: usize,
    /// Use edges in live use lists.
    pub uses: usize,
    pub spills: Spills,
}

impl SsaStorage {
    fn scan<T>(
        arena: &Arena<SSAValue, T>,
        info: impl Fn(&T) -> (bool, Option<&SmallVec<[Use; 2]>>),
    ) -> Self {
        let (mut live, mut unresolved, mut uses) = (0, 0, 0);
        let mut spills = Spills::default();
        for slot in arena.iter() {
            live += 1;
            let (missing, list) = info(slot);
            unresolved += usize::from(missing);
            if let Some(list) = list {
                uses += list.len();
                spills.record::<Use>(list.spilled(), list.capacity());
            }
        }
        Self {
            slots: Slots::with_live(arena, live),
            unresolved,
            uses,
            spills,
        }
    }
}

/// A snapshot of every arena a stage owns. Besides the arena slots it counts
/// the two inline-capacity lists that can spill: SSA use lists and block
/// predecessor lists. Other nested allocations (block arguments, signatures,
/// graph adjacency, specialization records, module and symbol tables'
/// contents) and the stage's symbol intern table are not included.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct StageReport {
    pub statements: Slots,
    pub ssa: SsaStorage,
    pub blocks: Slots,
    /// Live block predecessor lists backed by an external allocation.
    pub predecessors: Spills,
    pub cfgs: Slots,
    pub digraphs: Slots,
    pub ungraphs: Slots,
    pub staged_functions: Slots,
    pub modules: Slots,
}

impl StageReport {
    pub fn measure<S: MeasuredStage>(stage: &S) -> Self {
        let mut predecessors = Spills::default();
        for block in stage.block_arena().iter() {
            let list = block.predecessor_list();
            predecessors.record::<Block>(list.spilled(), list.capacity());
        }
        Self {
            statements: Slots::measure(stage.statement_arena()),
            ssa: stage.ssa_storage(),
            blocks: Slots::measure(stage.block_arena()),
            predecessors,
            cfgs: Slots::measure(stage.cfg_arena()),
            digraphs: Slots::measure(stage.digraph_arena()),
            ungraphs: Slots::measure(stage.ungraph_arena()),
            staged_functions: Slots::measure(stage.staged_function_arena()),
            modules: Slots::measure(stage.module_arena()),
        }
    }

    /// Arena slots plus spilled use and predecessor lists.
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
        .map(Slots::reserved_bytes)
        .sum::<usize>()
            + self.ssa.spills.bytes
            + self.predecessors.bytes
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
    /// wrapped variants: `Arith(Add { .. })` becomes `Arith::Add`. Formats the
    /// whole statement, so prefer a hand-written key on hot paths.
    pub fn variant_name(op: &impl Debug) -> String {
        let text = format!("{op:?}");
        let mut name = String::new();
        let mut rest = text.as_str();
        while rest.starts_with(|c: char| c.is_alphabetic() || c == '_') {
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            if !name.is_empty() {
                name.push_str("::");
            }
            name.push_str(&rest[..end]);
            let Some(inner) = rest[end..].strip_prefix('(') else {
                break;
            };
            rest = inner;
        }
        name
    }
}
