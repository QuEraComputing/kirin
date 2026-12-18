//! Changing the type of an existing value in place.
//!
//! Type inference over finalized IR refines the types its values were built
//! with. A type is not part of the IR's structure: no derived mirror depends
//! on it, so changing one leaves ids, kinds, uses and topology intact. It is
//! still an edit, recorded as [`MutationEvent::ChangedType`] like any other,
//! so a pass that only refines types counts as having edited the stage.

use crate::arena::GetInfoMut;
use crate::{Dialect, SSAValue};

use crate::rewrite::rewriter::{MutationEvent, RewriteError, Rewriter};

impl<'a, L: Dialect> Rewriter<'a, L> {
    /// Set the type of `value` to `ty`, returning its previous type.
    ///
    /// Records [`MutationEvent::ChangedType`] for a live value whose type
    /// changes; setting the type it already has is a no-op and records no
    /// event. A [`new_result`](Rewriter::new_result) value not bound yet takes
    /// `ty` when [`Rewriter::create`] binds it, and records nothing now: the
    /// statement's [`MutationEvent::CreatedStatement`] covers it. Returns
    /// [`RewriteError::UnknownValue`] for any other value that is not live.
    ///
    /// Only the value's own type changes. Some types are also stored
    /// elsewhere, and keeping those in step is the caller's job, as for any
    /// other well-typedness contract (invariant I4 in
    /// `docs/design/rewrite-engine.md`), which the pass boundary does not
    /// check:
    ///
    /// - the entry-block arguments of a specialization's body mirror the
    ///   [`Signature`](crate::Signature) its definition statement declares,
    ///   which is what [`HasSignature`](crate::HasSignature) reads, what
    ///   `specialize()` checks against the interface, and what dispatch
    ///   matches on. Re-typing such an argument leaves that signature as it
    ///   was; redefine the specialization with a matching signature through
    ///   [`StageInfo::with_builder`](crate::StageInfo::with_builder).
    /// - a result whose type a dialect computes from the statement's fields,
    ///   such as `#[kirin(type = value.type_of())]`, is recomputed from those
    ///   fields only when the statement is built again.
    pub fn set_ssa_type(
        &mut self,
        value: impl Into<SSAValue>,
        ty: L::Type,
    ) -> Result<L::Type, RewriteError> {
        let value: SSAValue = value.into();
        if let Some(unbound) = self.unbound_ssa_results.get_mut(&value) {
            return Ok(std::mem::replace(unbound, ty));
        }
        let info = value
            .get_info_mut(self.stage)
            .ok_or(RewriteError::UnknownValue(value))?;
        if *info.ty() == ty {
            return Ok(ty);
        }
        let previous = info.ty().clone();
        info.set_ty(ty);
        self.events.push(MutationEvent::ChangedType { value });
        Ok(previous)
    }
}
