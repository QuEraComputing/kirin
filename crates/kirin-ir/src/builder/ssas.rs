//! A builder's SSA values, in two tiers.
//!
//! The values the stage had when the builder borrowed it stay in its typed
//! arena: each has a type and a resolved kind, and they stay that way. The
//! values the builder creates go in a layer of [`BuilderSSAInfo`], numbered
//! after the arena's slots, where they may lack a type or have a placeholder
//! kind until the session ends. Ending it checks and appends only the layer.

use crate::arena::{Arena, Id, Item};
use crate::node::ssa::{BuilderSSAInfo, BuilderSSAKind, SSAInfo, SSAKind, SSAValue, Use};
use crate::{Dialect, FinalizeError, Symbol};

pub(crate) struct BuilderSSAs<L: Dialect> {
    /// The stage's values, typed and resolved.
    finished: Arena<SSAValue, Option<SSAInfo<L>>>,
    /// The values created since, the first numbered `finished.len()`.
    layer: Arena<SSAValue, BuilderSSAInfo<L>>,
}

impl<L: Dialect> Default for BuilderSSAs<L> {
    fn default() -> Self {
        Self::from(Arena::default())
    }
}

impl<L: Dialect> From<Arena<SSAValue, Option<SSAInfo<L>>>> for BuilderSSAs<L> {
    fn from(finished: Arena<SSAValue, Option<SSAInfo<L>>>) -> Self {
        Self {
            finished,
            layer: Arena::default(),
        }
    }
}

/// A builder's SSA value: one the stage already had, or one the builder
/// created, which may still lack a type or have a placeholder kind.
#[derive(Debug)]
pub enum SSARef<'a, L: Dialect> {
    Finished(&'a SSAInfo<L>),
    New(&'a BuilderSSAInfo<L>),
}

impl<L: Dialect> Clone for SSARef<'_, L> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<L: Dialect> Copy for SSARef<'_, L> {}

/// Mutable access to a builder's SSA value. A value the stage already had
/// can only be given a type and a resolved kind; only a new value can hold
/// a placeholder.
///
/// Retyping a value the stage already had leaves the session incremental:
/// no derived metadata reads a value's type. Changing its kind does not, as
/// graph topology reads which statement a value is a result of.
#[derive(Debug)]
pub struct SSAMut<'a, L: Dialect>(Target<'a, L>);

#[derive(Debug)]
enum Target<'a, L: Dialect> {
    /// A value the stage had, with its arena's write mark if it is sealed.
    Finished(&'a mut SSAInfo<L>, Option<&'a mut bool>),
    New(&'a mut BuilderSSAInfo<L>),
}

impl<'a, L: Dialect> SSARef<'a, L> {
    pub fn id(self) -> SSAValue {
        match self {
            Self::Finished(info) => info.id(),
            Self::New(info) => info.id(),
        }
    }

    pub fn name(self) -> Option<Symbol> {
        match self {
            Self::Finished(info) => info.name(),
            Self::New(info) => info.name(),
        }
    }

    /// The type, which only a new value may lack.
    pub fn ty(self) -> Option<&'a L::Type> {
        match self {
            Self::Finished(info) => Some(info.ty()),
            Self::New(info) => info.ty(),
        }
    }

    /// The kind, which only a new value may have as a placeholder.
    pub fn builder_kind(self) -> BuilderSSAKind {
        match self {
            Self::Finished(info) => (*info.kind()).into(),
            Self::New(info) => *info.builder_kind(),
        }
    }

    pub fn uses(self) -> &'a [Use] {
        match self {
            Self::Finished(info) => info.uses(),
            Self::New(info) => info.uses(),
        }
    }
}

impl<L: Dialect> SSAMut<'_, L> {
    /// The value as it reads now.
    pub fn as_ref(&self) -> SSARef<'_, L> {
        match &self.0 {
            Target::Finished(info, _) => SSARef::Finished(info),
            Target::New(info) => SSARef::New(info),
        }
    }

    pub fn set_ty(&mut self, ty: L::Type) {
        match &mut self.0 {
            Target::Finished(info, _) => info.set_ty(ty),
            Target::New(info) => info.set_ty(ty),
        }
    }

    /// Give the value a resolved kind.
    pub fn set_kind(&mut self, kind: SSAKind) {
        match &mut self.0 {
            Target::Finished(info, mark) => {
                if let Some(written) = mark {
                    **written = true;
                }
                info.kind = kind;
            }
            Target::New(info) => info.set_builder_kind(kind.into()),
        }
    }
}

impl<L: Dialect> BuilderSSAs<L> {
    /// The stage's values, typed and resolved.
    pub(crate) fn finished(&self) -> &Arena<SSAValue, Option<SSAInfo<L>>> {
        &self.finished
    }

    /// The values created since, numbered after [`finished`](Self::finished).
    pub(crate) fn layer(&self) -> &Arena<SSAValue, BuilderSSAInfo<L>> {
        &self.layer
    }

    /// The id the next value will get.
    pub(crate) fn next_id(&self) -> SSAValue {
        SSAValue::from(Id::from_raw(
            self.finished.len().saturating_add(self.layer.len()),
        ))
    }

    /// Create a value in the layer; `make` receives its id.
    pub(crate) fn alloc(&mut self, make: impl FnOnce(SSAValue) -> BuilderSSAInfo<L>) -> SSAValue {
        let id = self.next_id();
        let _ = self.layer.alloc(make(id));
        id
    }

    /// Where `ssa` is in the layer, if it is in the layer at all.
    fn layer_slot(&self, ssa: SSAValue) -> Option<SSAValue> {
        let raw = Id::from(ssa).raw().checked_sub(self.finished.len())?;
        Some(SSAValue::from(Id::from_raw(raw)))
    }

    pub(crate) fn get(&self, ssa: SSAValue) -> Option<SSARef<'_, L>> {
        match self.layer_slot(ssa) {
            Some(slot) => self.layer.get(slot).map(|item| SSARef::New(&**item)),
            None => self.finished.get(ssa)?.as_ref().map(SSARef::Finished),
        }
    }

    pub(crate) fn get_mut(&mut self, ssa: SSAValue) -> Option<SSAMut<'_, L>> {
        match self.layer_slot(ssa) {
            Some(slot) => self
                .layer
                .get_mut(slot)
                .map(|item| SSAMut(Target::New(&mut **item))),
            None => {
                // Only `set_kind` reaches a mirror, and it sets the mark.
                let (item, mark) = self.finished.get_mut_with_mark(ssa)?;
                let info = item.data.as_mut()?;
                Some(SSAMut(Target::Finished(info, mark)))
            }
        }
    }

    /// A value this builder created, which alone may hold a placeholder.
    pub(crate) fn new_mut(&mut self, ssa: SSAValue) -> Option<&mut BuilderSSAInfo<L>> {
        let slot = self.layer_slot(ssa)?;
        self.layer.get_mut(slot).map(|item| &mut **item)
    }

    pub(crate) fn delete(&mut self, ssa: SSAValue) -> bool {
        match self.layer_slot(ssa) {
            Some(slot) => self.layer.delete(slot),
            None => self.finished.delete(ssa),
        }
    }

    /// Every live value, the stage's first.
    pub(crate) fn iter(&self) -> impl Iterator<Item = SSARef<'_, L>> {
        let finished = self.finished.iter().filter_map(|item| item.as_ref());
        let layer = self.layer.iter().map(|item| SSARef::New(&**item));
        finished.map(SSARef::Finished).chain(layer)
    }

    pub(crate) fn begin_frame(&mut self) {
        self.finished.begin_frame();
        self.layer.begin_frame();
    }

    pub(crate) fn rollback_frame(&mut self) {
        self.finished.rollback_frame();
        self.layer.rollback_frame();
    }

    pub(crate) fn commit_frame(&mut self) {
        self.finished.commit_frame();
        self.layer.commit_frame();
    }

    /// Check that every value the builder created may enter a finalized
    /// stage, reporting the first that may not. Costs the number of new
    /// values: the stage's own are typed and resolved already.
    pub(crate) fn check(&self) -> Result<(), FinalizeError> {
        self.layer.iter().try_for_each(|item| item.check())
    }

    /// Append the layer to the stage's arena, keeping ids. A value that
    /// fails [`check`](Self::check) becomes an empty slot, as a deleted one
    /// does. Costs the number of new values.
    pub(crate) fn into_finished(self) -> Arena<SSAValue, Option<SSAInfo<L>>> {
        let Self {
            mut finished,
            layer,
        } = self;
        // Collected on its own, so the conversion can reuse the layer's
        // allocation.
        let converted: Vec<_> = layer
            .items
            .into_iter()
            .map(|item| Item {
                deleted: item.deleted,
                data: match item.deleted {
                    true => None,
                    false => item.data.finalize().ok(),
                },
            })
            .collect();
        finished.append(converted);
        finished
    }
}
