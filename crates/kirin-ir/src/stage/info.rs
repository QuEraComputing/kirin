use std::ops::{Deref, DerefMut};

#[cfg(feature = "serde")]
use rustc_hash::FxHashSet;

use crate::arena::Arena;
#[cfg(feature = "serde")]
use crate::arena::Id;
use crate::node::ssa::SSAInfo;
use crate::{BuilderStageInfo, Dialect, node::*};

use super::arenas::Arenas;

/// Finalized IR for a single compilation stage.
///
/// `StageInfo` holds the node arenas (blocks, statements, cfgs, graphs,
/// functions) and a clean SSA arena where every value has a resolved type and
/// kind. It is the read-only output of [`BuilderStageInfo::finalize`].
///
/// # SSA tombstones
///
/// The SSA arena stores `Option<SSAInfo<L>>`: live items are `Some(info)`,
/// deleted (tombstoned) items are `None`. This avoids the need for `unsafe`
/// zeroed memory and guarantees that stale IDs pointing at deleted slots
/// never yield invalid data — they yield `None` instead.
///
/// # Optional reverse-use positions
///
/// The `use-positions` feature accelerates repeated operand replacement on
/// high-fan-out values. It caches checked offsets alongside this stage, keeps
/// the first 32 entries unindexed and starts tracking published lists at 64
/// uses. The cache consumes extra memory and can slow one-off edits. It is
/// rebuilt from the stored use order after deserialization. The serialized
/// stage and the public use lists keep the same representation.
///
/// # Obtaining a `StageInfo`
///
/// Build IR with [`BuilderStageInfo`], then call
/// [`finalize()`](crate::BuilderStageInfo::finalize):
///
/// ```ignore
/// let mut builder = BuilderStageInfo::<MyDialect>::default();
/// // ... construct IR ...
/// let stage: StageInfo<MyDialect> = builder.finalize().unwrap();
/// ```
///
/// # Querying
///
/// Use [`GetInfo`](crate::GetInfo) to look up node info by ID:
///
/// ```ignore
/// let block_info = block.expect_info(&stage);
/// let ssa_info = ssa_value.expect_info(&stage);   // SSAInfo with ty: L::Type
/// let stmts: Vec<_> = block.statements(&stage).collect();
/// ```
///
/// # Constructing new functions on an existing `StageInfo`
///
/// When working through a [`Program`](crate::Program), stages are stored as
/// `StageInfo`. To add new functions, use [`with_builder`](Self::with_builder)
/// which temporarily converts to a [`BuilderStageInfo`]:
///
/// ```ignore
/// let stage: &mut StageInfo<MyDialect> = program.stage_mut(stage_id).unwrap();
/// stage.with_builder(|b| {
///     // b is &mut BuilderStageInfo<MyDialect>
///     let sig = Signature::new().takes([MyType::I64]).returns(MyType::I64);
///     let sf = b.staged_function().name(func_name).signature(sig.clone()).new().unwrap();
///
///     let arg = b.block_argument().index(0);
///     let ret = b.statement().definition(MyDialect::Return(arg)).new();
///     let block = b.block().argument(MyType::I64).terminator(ret).new();
///     let cfg = b.cfg().add_block(block).new();
///     // The definition statement owns the specialization's signature.
///     let definition = b.statement().definition(MyDialect::Function(cfg, sig)).new();
///
///     b.specialize()
///         .staged_func(sf)
///         .definition(definition)
///         .new()
///         .unwrap();
/// });
/// // stage is back to StageInfo with the new function added
/// ```
#[derive(Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[cfg_attr(
    feature = "serde",
    serde(bound(serialize = "L: serde::Serialize, L::Type: serde::Serialize"))
)]
pub struct StageInfo<L: Dialect> {
    pub(crate) nodes: Arenas<L>,
    #[cfg(feature = "use-positions")]
    #[cfg_attr(feature = "serde", serde(skip))]
    pub(crate) positions: super::positions::Positions,
    pub(crate) ssas: Arena<SSAValue, Option<SSAInfo<L>>>,
}

#[cfg(feature = "serde")]
impl<'de, L> serde::Deserialize<'de> for StageInfo<L>
where
    L: Dialect + serde::Deserialize<'de>,
    L::Type: serde::Deserialize<'de>,
{
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;

        #[derive(serde::Deserialize)]
        #[serde(rename = "StageInfo")]
        #[serde(bound(
            deserialize = "L: serde::Deserialize<'de>, L::Type: serde::Deserialize<'de>"
        ))]
        struct Stored<L: Dialect> {
            nodes: Arenas<L>,
            ssas: Arena<SSAValue, Option<SSAInfo<L>>>,
        }
        let Stored { mut nodes, ssas } = Stored::<L>::deserialize(deserializer)?;

        let mut attached = FxHashSet::default();
        for (raw, module) in nodes.modules.arena().items.iter().enumerate() {
            if module.deleted() {
                continue;
            }
            let module_id = Module::from(Id(raw));
            if module.id() != module_id {
                return Err(D::Error::custom("module ID does not match its arena slot"));
            }
            if let Some(name) = module.name()
                && nodes.symbols.resolve(name).is_none()
            {
                return Err(D::Error::custom("unknown module name symbol"));
            }

            // Follow the same forward chain and length as module member
            // iteration, with checked accesses because the input is serialized.
            let members = module.members();
            let mut next = members.head().copied();
            for _ in 0..members.len() {
                let member = next.ok_or_else(|| {
                    D::Error::custom("module member list is shorter than its length")
                })?;
                let info = nodes
                    .statements
                    .get(member)
                    .ok_or_else(|| D::Error::custom("module member is missing or deleted"))?;
                if info.parent != Some(StatementParent::Module(module_id)) {
                    return Err(D::Error::custom("module member has the wrong parent"));
                }
                if !attached.insert(member) {
                    return Err(D::Error::custom(
                        "repeated statement in a module member list",
                    ));
                }
                next = info.node.next;
            }
            if next.is_some() {
                return Err(D::Error::custom("module member list exceeds its length"));
            }
        }
        for (raw, info) in nodes.statements.items.iter().enumerate() {
            if info.deleted() {
                continue;
            }
            if let (Some(StatementParent::Module(module)), Some(name)) =
                (info.parent, info.definition.module_symbol())
            {
                let statement = Statement::from(Id(raw));
                if !attached.contains(&statement) {
                    return Err(D::Error::custom(
                        "named statement is not in its module's member list",
                    ));
                }
                let spelled = nodes
                    .symbols
                    .resolve(name)
                    .ok_or_else(|| D::Error::custom("unknown module member symbol"))?;
                nodes
                    .modules
                    .insert_symbol(module, name, statement)
                    .map_err(|_| D::Error::custom(format!("duplicate module symbol @{spelled}")))?;
            }
        }
        #[cfg(feature = "use-positions")]
        let positions = {
            let mut positions = super::positions::Positions::new(nodes.statements.len());
            for (raw, item) in ssas.items.iter().enumerate() {
                if item.deleted() {
                    continue;
                }
                if let Some(info) = &item.data {
                    // Never size the pair table from an unchecked wire ID.
                    for &site in info.uses() {
                        if let Use::StatementOperand { stmt, .. } = site
                            && Id::from(stmt).raw() >= nodes.statements.len()
                        {
                            return Err(D::Error::custom("unknown use site statement"));
                        }
                    }
                    positions.record(raw, info.uses(), 0);
                }
            }
            positions
        };
        Ok(Self {
            nodes,
            ssas,
            #[cfg(feature = "use-positions")]
            positions,
        })
    }
}

impl<L> Default for StageInfo<L>
where
    L: Dialect,
{
    fn default() -> Self {
        Self {
            nodes: Arenas::default(),
            ssas: Arena::default(),
            #[cfg(feature = "use-positions")]
            positions: Default::default(),
        }
    }
}

impl<L> Clone for StageInfo<L>
where
    L: Dialect,
    StatementInfo<L>: Clone,
    Option<SSAInfo<L>>: Clone,
{
    fn clone(&self) -> Self {
        Self {
            nodes: self.nodes.clone(),
            ssas: self.ssas.clone(),
            #[cfg(feature = "use-positions")]
            positions: self.positions.clone(),
        }
    }
}

impl<L: Dialect> Deref for StageInfo<L> {
    type Target = Arenas<L>;

    fn deref(&self) -> &Self::Target {
        &self.nodes
    }
}

impl<L: Dialect> DerefMut for StageInfo<L> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.nodes
    }
}

impl<L: Dialect> StageInfo<L> {
    /// Get a reference to the SSA values arena.
    ///
    /// The arena stores `Option<SSAInfo<L>>`: live items are `Some(info)`,
    /// deleted (tombstoned) items are `None`.
    pub fn ssa_arena(&self) -> &Arena<SSAValue, Option<SSAInfo<L>>> {
        &self.ssas
    }

    /// Temporarily convert to a [`BuilderStageInfo`] for construction, then
    /// convert back.
    ///
    /// This is the bridge for code that holds `&mut StageInfo<L>` (e.g. via
    /// [`Program::stage_mut`](crate::Program::stage_mut) or
    /// [`HasStageInfo`](crate::HasStageInfo)) but needs builder methods.
    ///
    /// The SSA arena is converted in each direction (O(n)), so prefer
    /// batching construction inside a single `with_builder` call rather than
    /// calling it per-statement.
    ///
    /// # Panics and partial construction
    ///
    /// A panic inside `f` resumes after the stage has been put back, so `self`
    /// holds whatever had been built when the panic struck.
    ///
    /// Derived metadata is reinstalled on both paths via `finalize_unchecked()`
    /// which discards any issues found about the authoritative IR. So a
    /// half-built stage comes back with mirrors derived from whatever state it
    /// is in, rather than with a diagnosis. Run
    /// [`verify_derived`](crate::verify_derived) if you need one.
    pub fn with_builder<R>(&mut self, f: impl FnOnce(&mut BuilderStageInfo<L>) -> R) -> R {
        let stage = std::mem::take(self);
        let mut builder = BuilderStageInfo::from(stage);

        // `builder` outlives the catch, so the stage can be put back on both
        // paths. We hand back the half-built IR rather than lose it.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut builder)));
        *self = builder.finalize_unchecked();

        match result {
            Ok(value) => value,
            // Not `panic!`: this re-raises the original payload without
            // running the panic hook a second time.
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
}
