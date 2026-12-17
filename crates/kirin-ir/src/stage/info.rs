use std::ops::{Deref, DerefMut};

#[cfg(feature = "serde")]
use rustc_hash::FxHashSet;

use crate::arena::Arena;
#[cfg(feature = "serde")]
use crate::arena::Id;
use crate::node::ssa::SSAInfo;
use crate::{Builder, BuilderStageInfo, Dialect, node::*};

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
/// which temporarily converts to a [`BuilderStageInfo`] and lends the closure
/// a [`Builder`] handle to it:
///
/// ```ignore
/// let stage: &mut StageInfo<MyDialect> = program.stage_mut(stage_id).unwrap();
/// stage.with_builder(|b| {
///     // b is &mut Builder<'_, MyDialect>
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
pub struct StageInfo<L: Dialect> {
    #[cfg(feature = "dense-uses")]
    pub(super) reverse: super::reverse::Reverse,
    pub(crate) nodes: Arenas<L>,
    // Private to `stage`: allocation, deletion and binding go through
    // `StageInfo::{allocate_ssa, delete_ssa, bind_ssa}`, which keep the
    // reverse-use index in step.
    pub(super) ssas: Arena<SSAValue, Option<SSAInfo<L>>>,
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
            ssas: super::wire::StoredValues<L::Type>,
        }
        let Stored { mut nodes, ssas } = Stored::<L>::deserialize(deserializer)?;

        let mut attached = FxHashSet::default();
        for (raw, module) in nodes.modules.arena().items.iter().enumerate() {
            if module.deleted() {
                continue;
            }
            let module_id = Module::from(Id::from_raw(raw));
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
                let statement = Statement::from(Id::from_raw(raw));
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
        Ok(super::wire::into_stage(nodes, ssas))
    }
}

impl<L> Default for StageInfo<L>
where
    L: Dialect,
{
    fn default() -> Self {
        Self {
            #[cfg(feature = "dense-uses")]
            reverse: Default::default(),
            nodes: Arenas::default(),
            ssas: Arena::default(),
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
            #[cfg(feature = "dense-uses")]
            reverse: self.reverse.clone(),
            nodes: self.nodes.clone(),
            ssas: self.ssas.clone(),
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
    /// Assemble a stage from its arenas and the reverse-use index kept apart
    /// from them: one [`into_parts`](Self::into_parts) gave out, or a default
    /// one, in which case the caller must install the derived metadata.
    pub(crate) fn from_parts(
        nodes: Arenas<L>,
        ssas: Arena<SSAValue, Option<SSAInfo<L>>>,
        reverse: super::reverse::ReverseIndex,
    ) -> Self {
        #[cfg(not(feature = "dense-uses"))]
        let super::reverse::NoReverse = reverse;
        Self {
            #[cfg(feature = "dense-uses")]
            reverse,
            nodes,
            ssas,
        }
    }

    /// Take the stage apart into its arenas and the reverse-use index kept
    /// apart from them, for a builder to carry untouched.
    pub(crate) fn into_parts(
        self,
    ) -> (
        Arenas<L>,
        Arena<SSAValue, Option<SSAInfo<L>>>,
        super::reverse::ReverseIndex,
    ) {
        #[cfg(feature = "dense-uses")]
        let reverse = self.reverse;
        #[cfg(not(feature = "dense-uses"))]
        let reverse = super::reverse::NoReverse;
        (self.nodes, self.ssas, reverse)
    }

    /// Open a builder-session frame on the SSA arena. A session never edits
    /// the reverse-use index, so undoing the frame leaves the index in step
    /// with the arena.
    #[cfg(test)]
    pub(crate) fn begin_ssa_frame(&mut self) {
        self.ssas.begin_frame();
    }

    /// Undo the innermost frame of the SSA arena. See
    /// [`begin_ssa_frame`](Self::begin_ssa_frame).
    pub(crate) fn rollback_ssa_frame(&mut self) {
        self.ssas.rollback_frame();
    }

    /// Close the innermost frame of the SSA arena, keeping its work.
    pub(crate) fn commit_ssa_frame(&mut self) {
        self.ssas.commit_frame();
    }

    /// Seal the SSA arena once its derived metadata covers every slot.
    pub(crate) fn seal_ssas(&mut self, derivation: u64) {
        self.ssas.seal(derivation);
    }

    /// The finalized record of a live SSA value, for editing its metadata.
    /// Liveness cannot change through it.
    pub(crate) fn ssa_info_mut(&mut self, value: SSAValue) -> Option<&mut SSAInfo<L>> {
        (**self.ssas.get_mut(value)?).as_mut()
    }

    /// Get a reference to the SSA values arena.
    ///
    /// The arena stores `Option<SSAInfo<L>>`: live items are `Some(info)`,
    /// deleted (tombstoned) items are `None`.
    pub fn ssa_arena(&self) -> &Arena<SSAValue, Option<SSAInfo<L>>> {
        &self.ssas
    }

    /// Lend the stage to a [`BuilderStageInfo`] for construction, then take
    /// it back. `f` builds through a [`Builder`] handle to it.
    ///
    /// This is the bridge for code that holds `&mut StageInfo<L>` (e.g. via
    /// [`Program::stage_mut`](crate::Program::stage_mut) or
    /// [`HasStageInfo`](crate::HasStageInfo)) but needs builder methods.
    ///
    /// The builder borrows the stage's arenas unchanged and keeps the SSA
    /// values it creates apart, so ending the session checks and converts
    /// only those. Metadata is derived only for what the session added, as
    /// long as it only added IR: new statements inside new containers, which
    /// may use existing values and target existing blocks. If it changed
    /// anything that already existed, the whole stage is derived again. So a
    /// call costs what it builds, not the size of the stage.
    ///
    /// A session is all-or-nothing. If it fails, it is undone: the stage is
    /// exactly as it was before the call. Everything the session created is
    /// removed, so the next ids are as they were, and every item that existed
    /// before is restored, including its derived metadata. Undoing costs what
    /// the session did, and leaves the stage sealed as it was, so the next
    /// session again costs only what it builds. To undo part of a session
    /// and go on, use a [`Savepoint`](crate::Savepoint).
    ///
    /// `with_builder` does not look at what `f` returns: a session is undone
    /// only if `f` panics or the end-of-session check fails. If `f` returns
    /// a `Result`, its `Err` keeps whatever `f` built before failing. For a
    /// fallible session, use [`try_with_builder`](Self::try_with_builder),
    /// which undoes the session when `f` fails.
    ///
    /// # Errors
    ///
    /// The first SSA value the session created that is unresolved, a test
    /// placeholder, or untyped, as a [`FinalizeError`](crate::FinalizeError)
    /// naming it. Otherwise, if what was derived holds a reference to
    /// something that is not live in this stage (an operand or yield naming
    /// a value that was never allocated or was deleted; a successor or
    /// parent naming such a block or container; a value whose kind names
    /// such a statement, block or graph as its owner), every such
    /// [`Finding`](crate::Finding) as
    /// [`FinalizeError::MalformedIR`](crate::FinalizeError::MalformedIR).
    /// Like the derivation, the check covers only what the session added
    /// unless it changed something older. Either way the session is undone.
    ///
    /// IR ids carry no stage, so an id taken from another stage is caught
    /// only when its index names nothing live here. If it does, it is
    /// indistinguishable from that local item and silently refers to it.
    ///
    /// # Hazards
    ///
    /// Undoing a session frees the ids it handed out, and the next session
    /// hands them out again, as [`rollback_to`](crate::BuilderStageInfo::rollback_to)
    /// does. An id obtained inside a session that is undone (one smuggled
    /// out of `f` through a captured variable, say) must not be used
    /// afterwards: it names nothing, or whatever is created next in its
    /// place, and nothing reports the mix-up.
    ///
    /// # Panics
    ///
    /// A panic inside `f` undoes the session, as an error does, and then
    /// resumes. So does a panic while the session is checked, in a dialect's
    /// [`HasArguments`](crate::HasArguments) say, after `f` has returned.
    ///
    /// The frames that undo the session live inside the builder, so it must
    /// not be replaced: its IR would leave with the old value. The
    /// [`Builder`] handle `f` is lent never gives out the session's
    /// [`BuilderStageInfo`](crate::BuilderStageInfo), so that builder cannot
    /// be taken, assigned over or swapped. The handle itself can be replaced
    /// only by a handle to a builder that outlives the session (one leaked
    /// with `Box::leak`, say); that redirects `f`'s later edits to the other
    /// builder, where they never reach the stage, but leaves the session's
    /// builder in place. As a backstop, ending the session checks in constant time
    /// that the builder in place is the one it lent, and panics if it is not,
    /// whether `f` returned a value, an error, or nothing; the stage is then
    /// left empty. If `f` was already panicking, that panic resumes instead
    /// of a second one, and the stage is likewise left empty.
    pub fn with_builder<R>(
        &mut self,
        f: impl FnOnce(&mut Builder<'_, L>) -> R,
    ) -> Result<R, crate::FinalizeError> {
        let (value, checked) = self.lend(f, |_| true);
        checked.map(|()| value)
    }

    /// [`with_builder`](Self::with_builder) for a fallible session. If `f`
    /// fails, the session is undone and its error returned; otherwise the
    /// end-of-session check is, converted into `E`, and a failed check also
    /// undoes the session.
    ///
    /// # Hazards
    ///
    /// As [`with_builder`](Self::with_builder): an id obtained inside a
    /// session that is undone must not be used afterwards.
    ///
    /// # Panics
    ///
    /// As [`with_builder`](Self::with_builder): a panic in `f` resumes after
    /// the session is undone, and a replaced builder panics, even when `f`
    /// returned `Err`.
    pub fn try_with_builder<T, E: From<crate::FinalizeError>>(
        &mut self,
        f: impl FnOnce(&mut Builder<'_, L>) -> Result<T, E>,
    ) -> Result<T, E> {
        let (value, checked) = self.lend(f, Result::is_ok);
        let value = value?;
        checked?;
        Ok(value)
    }

    /// Run `f` on the stage as a builder and put the stage back, keeping
    /// the session if `keep` accepts `f`'s value and it passes the
    /// end-of-session check, and undoing it otherwise. Returns `f`'s value
    /// with the check.
    fn lend<R>(
        &mut self,
        f: impl FnOnce(&mut Builder<'_, L>) -> R,
        keep: impl FnOnce(&R) -> bool,
    ) -> (R, Result<(), crate::FinalizeError>) {
        let stage = std::mem::take(self);
        let mut builder = BuilderStageInfo::from(stage);
        // The session's outermost frame: a savepoint whose serial no other
        // frame shares, so the end of the session can tell that the builder
        // it finds is the one it lent.
        let session = builder.savepoint();

        // `builder` outlives the catch, so the stage can be put back on both
        // paths. `f` gets a handle, which gives out no `&mut
        // BuilderStageInfo`, so it cannot replace `builder`; the check below
        // is a backstop.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            f(&mut Builder {
                inner: &mut builder,
            })
        }));
        if !builder.is_open(&session) {
            // The builder was replaced (`mem::take`, `mem::swap`, assignment),
            // and the IR with the frames that undo the session left with it.
            // Nothing here can restore the stage, so it is left empty, and
            // the replacement is dropped. A panic already unwinding goes on
            // unchanged rather than panicking again.
            drop(builder);
            match result {
                Ok(_) => panic!(
                    "the builder lent to this session was replaced; the session \
                     cannot be rolled back, and the stage is left empty"
                ),
                Err(payload) => std::panic::resume_unwind(payload),
            }
        }
        let keep = result.as_ref().is_ok_and(keep);
        // Puts the stage back even if deriving panics.
        let checked = builder.finish_session(&session, keep, self);

        match result {
            Ok(value) => (value, checked),
            // Not `panic!`: this re-raises the original payload without
            // running the panic hook a second time.
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
}
