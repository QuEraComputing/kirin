use crate::{Dialect, GetInfo, Id, PortParent, SSAKind, SSAValue, StageInfo};

/// A read-only index for repeated SSA kind lookups within one stage.
///
/// Unstable: it exists only with the `unstable-ssa-kind-index` feature and is
/// hidden from the docs. No in-tree pass uses it yet, and it may be replaced
/// by an owned table that an analysis database can cache and invalidate after
/// edits.
///
/// The index owns a dense copy of the kinds, leaving names, types, and use
/// lists in the stage. Its shared borrow prevents edits while queries are
/// still using it. Build a new index after a rewrite or ID remapping.
///
/// Count statement results among a sequence of inputs.
/// ```
/// use kirin_ir::{Dialect, SSAKind, SSAValue, StageInfo};
/// fn count_results<L: Dialect>(stage: &StageInfo<L>, inputs: &[SSAValue]) -> usize {
///     let kinds = stage.ssa_kind_index();
///     inputs.iter().filter(|&&value| matches!(kinds.get(value), Some(SSAKind::Result(..)))).count()
/// }
/// ```
/// A query cannot span a mutation.
/// ```compile_fail,E0502
/// use kirin_ir::{Dialect, Rewriter, SSAValue, StageInfo};
/// fn stale<L: Dialect>(stage: &mut StageInfo<L>, value: SSAValue) {
///     let kinds = stage.ssa_kind_index();
///     let rw = Rewriter::new(stage);
///     let _ = kinds.get(value);
/// }
/// ```
#[doc(hidden)]
pub struct SSAKindIndex<'a, L: Dialect> {
    stage: &'a StageInfo<L>,
    slots: Box<[PackedKind]>,
}

impl<L: Dialect> StageInfo<L> {
    /// Collect the SSA kinds for repeated, read-only definition queries.
    ///
    /// Unstable; see `SSAKindIndex`.
    ///
    /// Construction takes linear time and adds one small fixed-size entry per
    /// arena slot, including holes. Use ordinary `get_info` for occasional
    /// lookups or when the pass already needs the other SSA metadata.
    #[doc(hidden)]
    pub fn ssa_kind_index(&self) -> SSAKindIndex<'_, L> {
        // Preserve slot positions. Arena::iter() would skip tombstones and
        // shift every subsequent ID. Unchecked finalization can leave a
        // live slot with no SSAInfo, which also has no queryable kind.
        let slots = self
            .ssas
            .items
            .iter()
            .map(|slot| match slot.as_ref() {
                Some(info) if !slot.deleted() => PackedKind::new(*info.kind()),
                _ => PackedKind::ABSENT,
            })
            .collect();
        SSAKindIndex { stage: self, slots }
    }
}

impl<'a, L: Dialect> SSAKindIndex<'a, L> {
    /// The source stage, for resolving returned statement, block and port IDs.
    pub fn stage(&self) -> &'a StageInfo<L> {
        self.stage
    }

    /// Look up a value from the source stage. Missing and deleted slots return
    /// `None`. As with arena lookups, IDs from different stages may coincide.
    #[inline]
    pub fn get(&self, value: impl Into<SSAValue>) -> Option<SSAKind> {
        let value = value.into();
        match self.slots.get(Id::from(value).raw())?.decode()? {
            Decoded::Kind(kind) => Some(kind),
            Decoded::Wide => value.get_info(self.stage).map(|info| *info.kind()),
        }
    }
}

/// One index slot: the owner's arena position and a tagged result, argument
/// or port position, eight bytes in total. Every arena position fits in the
/// owner; a kind whose position does not fit is marked wide and read back
/// from the stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PackedKind {
    owner: u32,
    tagged: u32,
}

enum Decoded {
    Kind(SSAKind),
    Wide,
}

impl PackedKind {
    const TAG_SHIFT: u32 = 29;
    const POSITION_MASK: u32 = (1 << Self::TAG_SHIFT) - 1;
    const ABSENT_TAG: u32 = 0;
    const RESULT: u32 = 1;
    const BLOCK_ARGUMENT: u32 = 2;
    const DIGRAPH_PORT: u32 = 3;
    const UNGRAPH_PORT: u32 = 4;
    const WIDE: u32 = 7;

    const ABSENT: Self = Self {
        owner: 0,
        tagged: Self::ABSENT_TAG << Self::TAG_SHIFT,
    };

    fn new(kind: SSAKind) -> Self {
        let (tag, owner, position) = match kind {
            SSAKind::Result(statement, position) => (Self::RESULT, statement.into(), position),
            SSAKind::BlockArgument(block, position) => {
                (Self::BLOCK_ARGUMENT, block.into(), position)
            }
            SSAKind::Port(PortParent::DiGraph(graph), position) => {
                (Self::DIGRAPH_PORT, graph.into(), position)
            }
            SSAKind::Port(PortParent::UnGraph(graph), position) => {
                (Self::UNGRAPH_PORT, graph.into(), position)
            }
        };
        let owner: Id = owner;
        match (u32::try_from(owner.raw()), u32::try_from(position)) {
            (Ok(owner), Ok(position)) if position <= Self::POSITION_MASK => Self {
                owner,
                tagged: tag << Self::TAG_SHIFT | position,
            },
            _ => Self {
                owner: 0,
                tagged: Self::WIDE << Self::TAG_SHIFT,
            },
        }
    }

    #[inline]
    fn decode(self) -> Option<Decoded> {
        let owner = Id::from_raw(self.owner as usize);
        let position = (self.tagged & Self::POSITION_MASK) as usize;
        let kind = match self.tagged >> Self::TAG_SHIFT {
            Self::RESULT => SSAKind::Result(owner.into(), position),
            Self::BLOCK_ARGUMENT => SSAKind::BlockArgument(owner.into(), position),
            Self::DIGRAPH_PORT => SSAKind::Port(PortParent::DiGraph(owner.into()), position),
            Self::UNGRAPH_PORT => SSAKind::Port(PortParent::UnGraph(owner.into()), position),
            Self::WIDE => return Some(Decoded::Wide),
            _ => return None,
        };
        Some(Decoded::Kind(kind))
    }
}

#[cfg(test)]
mod tests {
    use super::{Decoded, PackedKind};
    use crate::testing::dialect::{TestLang, TestType};
    use crate::{Block, DiGraph, Id, PortParent, SSAInfo, SSAKind, StageInfo, Statement, UnGraph};

    fn roundtrip(kind: SSAKind) -> Option<SSAKind> {
        match PackedKind::new(kind).decode()? {
            Decoded::Kind(kind) => Some(kind),
            Decoded::Wide => None,
        }
    }

    #[test]
    fn packs_every_kind_and_marks_wide_ones() {
        let narrow = [
            SSAKind::Result(Statement::from(Id::from_raw(u32::MAX as usize - 1)), 0),
            SSAKind::BlockArgument(
                Block::from(Id::from_raw(3)),
                PackedKind::POSITION_MASK as usize,
            ),
            SSAKind::Port(PortParent::DiGraph(DiGraph::from(Id::from_raw(5))), 2),
            SSAKind::Port(PortParent::UnGraph(UnGraph::from(Id::from_raw(7))), 1),
        ];
        for kind in narrow {
            assert_eq!(roundtrip(kind), Some(kind));
        }
        let wide = [
            SSAKind::Result(
                Statement::from(Id::from_raw(0)),
                PackedKind::POSITION_MASK as usize + 1,
            ),
            SSAKind::BlockArgument(Block::from(Id::from_raw(0)), usize::MAX),
        ];
        for kind in wide {
            assert!(matches!(
                PackedKind::new(kind).decode(),
                Some(Decoded::Wide)
            ));
        }
        assert!(PackedKind::ABSENT.decode().is_none());
        assert_eq!(size_of::<PackedKind>(), 8);
    }

    #[test]
    fn wide_kinds_are_read_back_from_the_stage() {
        let mut stage = StageInfo::<TestLang>::default();
        let kind = SSAKind::Result(
            Statement::from(Id::from_raw(0)),
            PackedKind::POSITION_MASK as usize + 1,
        );
        let value = stage
            .ssas
            .alloc_with_id(|id| Some(SSAInfo::new(id, None, TestType::I32, kind)));
        assert_eq!(stage.ssa_kind_index().get(value), Some(kind));
    }

    #[test]
    fn indexes_arena_positions_after_compaction() {
        let mut stage = StageInfo::<TestLang>::default();
        let kind = SSAKind::BlockArgument(Block::from(Id::from_raw(0)), 0);
        // Deletion leaves the old payload in place until compaction.
        let dead = stage
            .ssas
            .alloc_with_id(|id| Some(SSAInfo::new(id, None, TestType::I32, kind)));
        let live = stage
            .ssas
            .alloc_with_id(|id| Some(SSAInfo::new(id, None, TestType::I32, kind)));
        assert!(stage.ssas.delete(dead));
        let kinds = stage.ssa_kind_index();
        assert_eq!(kinds.get(dead), None);
        assert_eq!(kinds.get(live), Some(kind));
        let map = stage.ssas.gc();
        let moved = map.get(live).unwrap();
        stage.ssas.get_mut(moved).unwrap().data.as_mut().unwrap().id = moved;
        let kinds = stage.ssa_kind_index();
        assert_eq!(kinds.get(moved), Some(kind));
        assert_eq!(kinds.get(live), None);
    }
}
