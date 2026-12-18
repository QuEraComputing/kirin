//! Deriving, installing and verifying every mirror of a stage together.

use crate::{Dialect, StageInfo};

use super::mirrors::block_body::{self, BlockBodyMap};
use super::mirrors::cfg_blocks::{self, CFGBlocksMap};
use super::mirrors::graph_topology::{self, DiGraphTopologyMap, UnGraphTopologyMap};
use super::mirrors::predecessors::{self, PredecessorMap};
use super::mirrors::uses::{self, UseMap};
use super::{DeriveError, Finding, Mismatch, Since, VerifyError, owners};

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

/// Derive every mirror from `since` on, with the findings about the
/// authoritative IR. See [`Since::incremental`].
pub(crate) fn derive_partial<L: Dialect>(
    stage: &StageInfo<L>,
    since: Since,
) -> (Mirrors, Vec<Finding>) {
    let mut findings = Vec::new();

    let uses = uses::derive(stage, since, &mut findings);
    let predecessors = predecessors::derive(stage, since, &mut findings);
    let block_bodies = block_body::derive(stage, since, &mut findings);
    let cfg_blocks = cfg_blocks::derive(stage, since, &mut findings);
    let digraph_topology = graph_topology::derive_digraphs(stage, since, &mut findings);
    let ungraph_topology = graph_topology::derive_ungraphs(stage, since, &mut findings);
    owners::check(stage, since, &mut findings);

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

/// Seal every arena that mirrors read or write, all under one new
/// derivation number, so that arenas sealed by different derivations (put
/// together through `DerefMut`, say) are told apart.
fn seal<L: Dialect>(stage: &mut StageInfo<L>) {
    let derivation = crate::builder::session::next_serial();
    stage.seal_ssas(derivation);
    stage.nodes.statements.seal(derivation);
    stage.nodes.blocks.seal(derivation);
    stage.nodes.cfgs.seal(derivation);
    stage.nodes.digraphs.seal(derivation);
    stage.nodes.ungraphs.seal(derivation);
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
