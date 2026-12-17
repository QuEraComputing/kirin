//! [`Builder`], the handle through which IR is built.

use std::fmt;
use std::ops::Deref;

use crate::{BuilderStageInfo, Dialect};

/// A handle that builds IR into a [`BuilderStageInfo`] it borrows.
///
/// [`StageInfo::with_builder`](crate::StageInfo::with_builder) lends its
/// session a `&mut Builder`. The handle builds and reads IR like the builder
/// it borrows, through the same methods, but it never gives out a `&mut
/// BuilderStageInfo`. So a session cannot take, swap or overwrite the
/// builder it was lent, whose frames undo the session if it fails. The
/// handle has no `Default` and no public constructor, and its lifetime keeps
/// a handle to a builder that lives shorter than the session from being
/// swapped in. A handle to a builder that outlives every session (one
/// leaked with `Box::leak`) can still be swapped in, but that only points
/// the closure at another builder: what it builds there never reaches the
/// stage, while the session's own builder stays in place.
///
/// An owned [`BuilderStageInfo`], one that is not lent to a session, has the
/// same methods itself, and lends a handle with
/// [`builder`](BuilderStageInfo::builder) to code written for a `&mut
/// Builder`.
///
/// Reads go through [`Deref`] to the [`BuilderStageInfo`].
pub struct Builder<'s, L: Dialect> {
    pub(crate) inner: &'s mut BuilderStageInfo<L>,
}

impl<L: Dialect> Deref for Builder<'_, L> {
    type Target = BuilderStageInfo<L>;

    fn deref(&self) -> &Self::Target {
        self.inner
    }
}

impl<L: Dialect> fmt::Debug for Builder<'_, L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Builder").field(&self.inner).finish()
    }
}

impl<L: Dialect> BuilderStageInfo<L> {
    /// A handle that builds into this builder, for code that takes a `&mut
    /// Builder` (what a [`with_builder`](crate::StageInfo::with_builder)
    /// session is lent).
    pub fn builder(&mut self) -> Builder<'_, L> {
        Builder { inner: self }
    }
}

/// Types that IR can be built into: an owned [`BuilderStageInfo`], the
/// [`Builder`] handle a session is lent, and a `&mut` reference to either.
///
/// Derive-generated constructors take `&mut impl AsBuildStage<L>`, so they
/// can be called with either, and produce a helpful compiler error when
/// someone passes a `&mut StageInfo` instead.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a builder stage — cannot construct IR on finalized `StageInfo`",
    note = "use `stage.with_builder(|b| {{ ... }})` to get a `&mut Builder` for construction"
)]
pub trait AsBuildStage<L: Dialect> {
    /// A [`Builder`] handle that builds into `self`.
    fn as_build_stage(&mut self) -> Builder<'_, L>;
}

impl<L: Dialect> AsBuildStage<L> for BuilderStageInfo<L> {
    fn as_build_stage(&mut self) -> Builder<'_, L> {
        self.builder()
    }
}

impl<L: Dialect> AsBuildStage<L> for Builder<'_, L> {
    fn as_build_stage(&mut self) -> Builder<'_, L> {
        Builder {
            inner: &mut *self.inner,
        }
    }
}

/// A mutable reference builds into what it points at, so generic callers such
/// as `EmitContext::new(&mut stage)` accept a `stage: &mut BuilderStageInfo<L>`
/// (deref coercion does not reach a generic parameter).
impl<L: Dialect, T: AsBuildStage<L> + ?Sized> AsBuildStage<L> for &mut T {
    fn as_build_stage(&mut self) -> Builder<'_, L> {
        (**self).as_build_stage()
    }
}
