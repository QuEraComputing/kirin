//! Derived metadata: derive, install, verify — never repair.
//!
//! A *mirror* is metadata that is fully recoverable from authoritative IR.
//! This is implemented in [`StageInfo`](crate::StageInfo) where the mirrors are
//! stored in the [`StageInfo::ssas`](crate::StageInfo::ssas) arenas, and the
//! authoritative IR is stored in the [`StageInfo::nodes`](crate::StageInfo::nodes)
//! arenas.
//!
//! Currently, there are five mirrors:
//!  1. [`SSAInfo::uses`](crate::SSAInfo) collects each SSA-value's uses. These
//!     mirror an SSA-value's uses in the IR's statement operand slots and `DiGraph` yield slots;
//!  2. [`BlockInfo::predecessors`](crate::BlockInfo) collects a block's predecessors.
//!     These mirror the successor references carried by terminators in the IR;
//!  3. [`BlockInfo::statements`](crate::BlockInfo) and
//!     [`BlockInfo::terminator`](crate::BlockInfo) summarize a block's body. These
//!     mirror the `prev`/`next` links on the block's member statements, partitioned
//!     into the non-terminator chain and the terminator that sits outside it;
//!  4. [`CFGInfo::blocks`](crate::node::CFGInfo) summarizes a CFG's block list. This mirrors the
//!     `prev`/`next` links on the blocks parented to that CFG;
//!  5. The member map and petgraph of every [`DiGraphInfo`](crate::DiGraphInfo) and
//!     [`UnGraphInfo`](crate::UnGraphInfo). These mirror the statements parented to the
//!     graph and the value-derived connectivity between them (see
//!     [`graph_topology`](self::mirrors::graph_topology)).
//!
//! Mirrors 3 and 4 are reconstructed by the shared chain walker [`derive_chains`](self::chain::derive_chains)
//!  in [`chain`](self::chain), which never reads the summary it is deriving.
//!
//! The authoritative slots in the IR are the ground truth; a mirror is a
//! cache over them that exists to answer the reverse question cheaply.
//!
//! All derived services follow a split:
//!
//! - [`derive_mirrors`] is **pure**: it reads a stage and computes what the
//!   mirrors *should* be, reporting [`Finding`]s when the authoritative IR is
//!   itself broken.
//! - [`install_mirrors`] writes them, and is used **only** at finalization,
//!   before a stage is published.
//! - [`verify_derived`] is **read-only**: it derives a fresh copy, compares it
//!   with what is installed, and throws the copy away.
//!
//! The two error types name the two different diagnoses:
//!
//! - [`DeriveError`] — the authoritative IR is corrupt (an operand names a
//!   tombstoned value, a terminator targets a deleted block).
//! - [`VerifyError::Mismatch`] — the authoritative IR is fine, but installed
//!   metadata disagrees with it, so the **mutation layer** is at fault.

mod chain;
mod compare;
mod error;
#[cfg(test)]
mod graph_tests;
mod mirrors;
#[cfg(test)]
mod since_tests;
#[cfg(test)]
mod tests;

pub use chain::{ChainDefect, ChainFinding};
pub use error::{DanglingParent, DeriveError, Finding, Mismatch, VerifyError};
pub use mirrors::block_body::BlockBody;

use std::marker::PhantomData;

use crate::arena::{Arena, Id, Identifier};
use crate::derived::mirrors::block_body::{self, BlockBodyMap};
use crate::derived::mirrors::cfg_blocks::{self, CFGBlocksMap};
use crate::{BlockParent, Dialect, StageInfo, StatementParent};

use self::mirrors::graph_topology::{self, DiGraphTopologyMap, UnGraphTopologyMap};
use self::mirrors::predecessors::{self, PredecessorMap};
use self::mirrors::uses::{self, UseMap};

/// A map from an arena id to a value, covering the arena's slots from `base`
/// on.
///
/// Used to collect the mirrors [`SSAInfo::uses`](crate::SSAInfo) and
/// [`BlockInfo::predecessors`](crate::BlockInfo) in one place.
/// The `I` parameter ensures through the type system that a `Block` cannot be
/// used to index an `SSAValue` map, and vice versa.
struct SlotMap<I: Identifier, T> {
    base: usize,
    slots: Vec<T>,
    marker: PhantomData<I>,
}

impl<I: Identifier, T: Clone + Default> SlotMap<I, T> {
    /// An empty map for the slots `base..end`.
    fn covering(base: usize, end: usize) -> Self {
        Self {
            base,
            slots: vec![T::default(); end - base],
            marker: PhantomData,
        }
    }

    /// An empty map for the slots of `source` from `base` on, tombstones
    /// included, so an id indexes both the source Arena and this SlotMap
    /// identically.
    fn since<U>(source: &Arena<I, U>, base: usize) -> Self {
        Self::covering(base, source.len())
    }

    /// An empty map over the same slots as `other`.
    fn like<U>(other: &SlotMap<I, U>) -> Self {
        Self::covering(other.base, other.base + other.slots.len())
    }
}

impl<I: Identifier, T> SlotMap<I, T> {
    fn get(&self, id: I) -> Option<&T> {
        let slot: Id = id.into();
        self.slots.get(slot.raw().checked_sub(self.base)?)
    }

    fn get_mut(&mut self, id: I) -> Option<&mut T> {
        let slot: Id = id.into();
        self.slots.get_mut(slot.raw().checked_sub(self.base)?)
    }

    fn into_iter(self) -> std::vec::IntoIter<T> {
        self.slots.into_iter()
    }

    /// Iterate `(id, &value)` over every covered slot, tombstones included.
    ///
    /// [`SlotMap::into_iter`] drops the id, but a caller that walks containers
    /// needs to know which one each entry belongs to.
    fn iter(&self) -> impl Iterator<Item = (I, &T)> {
        self.slots
            .iter()
            .enumerate()
            .map(|(raw, value)| (I::from(Id(self.base + raw)), value))
    }

    /// The first covered slot.
    fn base(&self) -> usize {
        self.base
    }

    fn len(&self) -> usize {
        self.slots.len()
    }
}

/// Where derivation starts in each arena that mirrors read or write.
///
/// Every slot below these marks is sealed and unchanged since its mirrors
/// were derived, and no new item names an older container, so the older
/// mirrors only gain what new items add to them. No sealed item names a slot
/// past the marks either: a derivation that finds a dangling reference leaves
/// the stage unsealed. A full derivation starts at zero everywhere.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Since {
    ssas: usize,
    statements: usize,
    blocks: usize,
    cfgs: usize,
    digraphs: usize,
    ungraphs: usize,
}

impl Since {
    /// Where an unchecked finalization of `stage` may start: past every
    /// sealed slot, if none of them was written and every new statement and
    /// block sits in a new container (or none). Otherwise everywhere at zero.
    ///
    /// Costs the number of new statements and blocks.
    pub(crate) fn incremental<L: Dialect>(stage: &StageInfo<L>) -> Self {
        let nodes = &stage.nodes;
        let marks = (
            stage.ssas.unwritten_sealed(),
            nodes.statements.unwritten_sealed(),
            nodes.blocks.unwritten_sealed(),
            nodes.cfgs.unwritten_sealed(),
            nodes.digraphs.unwritten_sealed(),
            nodes.ungraphs.unwritten_sealed(),
        );
        let (
            Some(ssas),
            Some(statements),
            Some(blocks),
            Some(cfgs),
            Some(digraphs),
            Some(ungraphs),
        ) = marks
        else {
            return Self::default();
        };
        let since = Self {
            ssas,
            statements,
            blocks,
            cfgs,
            digraphs,
            ungraphs,
        };
        let new = |id: Id, mark: usize| id.raw() >= mark;
        let statements_in_new_containers = nodes.statements.items[statements..]
            .iter()
            .filter(|item| !item.deleted())
            .all(|item| match item.parent {
                Some(StatementParent::Block(block)) => new(block.into(), blocks),
                Some(StatementParent::DiGraph(graph)) => new(graph.into(), digraphs),
                Some(StatementParent::UnGraph(graph)) => new(graph.into(), ungraphs),
                Some(StatementParent::Module(_)) | None => true,
            });
        let blocks_in_new_cfgs = nodes.blocks.items[blocks..]
            .iter()
            .filter(|item| !item.deleted())
            .all(|item| match item.parent {
                Some(BlockParent::CFG(cfg)) => new(cfg.into(), cfgs),
                Some(BlockParent::Statement(_)) | None => true,
            });
        if statements_in_new_containers && blocks_in_new_cfgs {
            since
        } else {
            Self::default()
        }
    }
}

/// Every derived mirror of one stage, collected by [`derive_mirrors`] in its
/// traversal of the IR. The mirrors' implementations live in [`mirrors`]; this is the
/// bundle they travel in together.
pub(crate) struct Mirrors {
    uses: UseMap,
    predecessors: PredecessorMap,
    block_bodies: BlockBodyMap,
    cfg_blocks: CFGBlocksMap,
    digraph_topology: DiGraphTopologyMap,
    ungraph_topology: UnGraphTopologyMap,
}

fn derive_partial<L: Dialect>(stage: &StageInfo<L>, since: Since) -> (Mirrors, Vec<Finding>) {
    let mut findings = Vec::new();

    let uses = uses::derive(stage, since, &mut findings);
    let predecessors = predecessors::derive(stage, since, &mut findings);
    let block_bodies = block_body::derive(stage, since, &mut findings);
    let cfg_blocks = cfg_blocks::derive(stage, since, &mut findings);
    let digraph_topology = graph_topology::derive_digraphs(stage, since, &mut findings);
    let ungraph_topology = graph_topology::derive_ungraphs(stage, since, &mut findings);

    (
        Mirrors {
            uses,
            predecessors,
            block_bodies,
            cfg_blocks,
            digraph_topology,
            ungraph_topology,
        },
        findings,
    )
}

/// Compute what every mirror of `stage` should be. Pure: `stage` is not written.
///
/// Component derivations share one findings buffer instead of returning early,
/// so a single scan reports every independent defect rather than stopping at
/// the first one.
pub(crate) fn derive_mirrors<L: Dialect>(stage: &StageInfo<L>) -> Result<Mirrors, DeriveError> {
    let (mirrors, findings) = derive_partial(stage, Since::default());

    if findings.is_empty() {
        Ok(mirrors)
    } else {
        Err(DeriveError::new(findings))
    }
}

/// Write derived mirrors into a stage and seal it: its mirrors now cover
/// every slot.
pub(crate) fn install_mirrors<L: Dialect>(stage: &mut StageInfo<L>, mirrors: Mirrors) {
    let Mirrors {
        uses,
        predecessors,
        block_bodies,
        cfg_blocks,
        digraph_topology,
        ungraph_topology,
    } = mirrors;
    uses.install(stage);
    predecessors.install(stage);
    block_bodies.install(stage);
    cfg_blocks.install(stage);
    digraph_topology.install(stage);
    ungraph_topology.install(stage);
    seal(stage);
}

/// Seal every arena that mirrors read or write.
fn seal<L: Dialect>(stage: &mut StageInfo<L>) {
    stage.ssas.seal();
    stage.nodes.statements.seal();
    stage.nodes.blocks.seal();
    stage.nodes.cfgs.seal();
    stage.nodes.digraphs.seal();
    stage.nodes.ungraphs.seal();
}

/// Unseal every arena that mirrors read or write, so the next derivation
/// covers every slot.
fn unseal<L: Dialect>(stage: &mut StageInfo<L>) {
    stage.ssas.unseal();
    stage.nodes.statements.unseal();
    stage.nodes.blocks.unseal();
    stage.nodes.cfgs.unseal();
    stage.nodes.digraphs.unseal();
    stage.nodes.ungraphs.unseal();
}

/// For use by `finish_session` (the end of [`StageInfo::with_builder`]):
/// derive from `since` on, install every entry that could be derived, and
/// return the findings about the authoritative IR, which the session reports.
///
/// Derives only from `since` on; see [`Since::incremental`]. If there was a
/// finding, the stage is left unsealed: a dangling reference may name an id
/// a later session allocates (an operand naming a future value, a successor
/// or parent naming a future block or graph), and only a full derivation
/// visits the older item that holds it. Valid IR stays sealed.
pub(crate) fn install_derived_mirrors<L: Dialect>(
    stage: &mut StageInfo<L>,
    since: Since,
) -> Result<(), Vec<Finding>> {
    let (mirrors, findings) = derive_partial(stage, since);
    install_mirrors(stage, mirrors);
    if findings.is_empty() {
        Ok(())
    } else {
        unseal(stage);
        Err(findings)
    }
}

/// Check that the mirrors installed in `stage` match a fresh derivation.
/// Read-only: the derived copy is compared and dropped.
///
/// # Errors
///
/// - [`VerifyError::Derive`] — the authoritative IR is corrupt, so no
///   comparison was possible. Investigate the IR.
/// - [`VerifyError::Mismatch`] — the IR is sound but installed metadata is
///   stale. Investigate the mutation path that produced it.
pub fn verify_derived<L: Dialect>(stage: &StageInfo<L>) -> Result<(), VerifyError> {
    let mirrors = derive_mirrors(stage)?;

    let mut mismatches: Vec<Mismatch> = Vec::new();
    mirrors.uses.verify(stage, &mut mismatches);
    mirrors.predecessors.verify(stage, &mut mismatches);
    mirrors.block_bodies.verify(stage, &mut mismatches);
    mirrors.cfg_blocks.verify(stage, &mut mismatches);
    mirrors.digraph_topology.verify(stage, &mut mismatches);
    mirrors.ungraph_topology.verify(stage, &mut mismatches);

    if mismatches.is_empty() {
        Ok(())
    } else {
        Err(VerifyError::Mismatch(mismatches))
    }
}
