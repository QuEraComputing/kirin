//! Reverse lists are addressed by SSA slot. A finalized stage is the only
//! owner of the dense lists. The builder keeps no reverse lists of its own:
//! finalization derives them.
//!
//! Every allocation, deletion and binding of a finalized SSA slot goes
//! through the methods here, which keep the dense index and its liveness
//! bitmap in step with the authoritative arena. The arena field is private
//! to the `stage` module, so no other code can update one without the other.
#[cfg(feature = "dense-uses")]
use crate::Arena;
use crate::Id;
use crate::{Dialect, GetInfo, SSAInfo, SSAValue, StageInfo, Use};
use smallvec::SmallVec;

pub(crate) type List = SmallVec<[Use; 2]>;

/// What a stage keeps of its reverse uses apart from its SSA records. A
/// builder session carries it untouched and hands it back when the session
/// ends; without `dense-uses` there is nothing to carry.
#[cfg(feature = "dense-uses")]
pub(crate) type ReverseIndex = Reverse;
#[cfg(not(feature = "dense-uses"))]
pub(crate) type ReverseIndex = NoReverse;

/// The empty [`ReverseIndex`] of the default layout, where each SSA record
/// holds its own reverse uses.
#[cfg(not(feature = "dense-uses"))]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct NoReverse;

#[cfg(feature = "dense-uses")]
#[derive(Clone, Debug, Default)]
pub(crate) struct Reverse {
    pub(super) lists: Vec<List>,
    // Missing words denote all live slots. This also covers freshly parsed
    // programs without tombstones. Pending results are unavailable until bound.
    unavailable: Vec<u64>,
}

#[cfg(feature = "dense-uses")]
impl Reverse {
    pub(super) fn new(
        ssas: &mut Arena<SSAValue, Option<SSAInfo<impl Dialect>>>,
        lists: Vec<List>,
    ) -> Self {
        assert_eq!(ssas.len(), lists.len());
        // Arena::map_live can reuse the builder's larger allocation. Release
        // it only when most of it is unused, so the next allocation after a
        // finalize does not reallocate the arena straight away.
        if ssas.items.capacity() / 2 > ssas.items.len() {
            ssas.items.shrink_to_fit();
        }
        let mut index = Self {
            lists,
            unavailable: Vec::new(),
        };
        for (raw, item) in ssas.items.iter().enumerate() {
            if item.deleted() || item.is_none() {
                index.hide(raw);
            }
        }
        index
    }

    #[inline]
    pub(super) fn live(&self, raw: usize) -> bool {
        raw < self.lists.len()
            && !self
                .unavailable
                .get(raw / 64)
                .is_some_and(|w| w & (1 << (raw % 64)) != 0)
    }

    fn hide(&mut self, raw: usize) {
        if raw / 64 >= self.unavailable.len() {
            self.unavailable.resize(raw / 64 + 1, 0);
        }
        self.unavailable[raw / 64] |= 1 << (raw % 64);
    }

    fn bind(&mut self, raw: usize) {
        self.unavailable[raw / 64] &= !(1 << (raw % 64));
    }

    fn push(&mut self, list: List, unavailable: bool) {
        let raw = self.lists.len();
        self.lists.push(list);
        if unavailable {
            self.hide(raw);
        }
    }

    /// Drop the slots from `len` on, with their liveness bits, so slots
    /// pushed later start out available.
    fn truncate(&mut self, len: usize) {
        self.lists.truncate(len);
        self.unavailable.truncate(len.div_ceil(64));
        if let Some(word) = self.unavailable.get_mut(len / 64) {
            *word &= (1 << (len % 64)) - 1;
        }
    }
}

impl<L: Dialect> StageInfo<L> {
    /// Reverse edges in their current order, including graph yields.
    ///
    /// # Panics
    /// Panics if the value is unknown, deleted or still awaiting binding.
    #[inline]
    pub fn uses(&self, value: impl Into<SSAValue>) -> &[Use] {
        let value = value.into();
        self.get_uses(value)
            .unwrap_or_else(|| panic!("no live SSA value for {value}"))
    }

    /// Returns no list for a deleted, unknown or unbound value.
    #[inline]
    pub fn get_uses(&self, value: impl Into<SSAValue>) -> Option<&[Use]> {
        let value = value.into();
        #[cfg(feature = "dense-uses")]
        {
            let raw = Id::from(value).raw();
            self.reverse
                .live(raw)
                .then(|| self.reverse.lists[raw].as_slice())
        }
        #[cfg(not(feature = "dense-uses"))]
        value.get_info(self).map(|info| info.uses.as_slice())
    }

    /// The list stored for slot `raw`, whether or not the slot is live. A
    /// tombstone keeps the list it had when it was deleted. For encoding and
    /// diagnostics only; readers want [`get_uses`](Self::get_uses).
    pub(crate) fn stored_uses(&self, raw: usize) -> &[Use] {
        #[cfg(feature = "dense-uses")]
        {
            self.reverse
                .lists
                .get(raw)
                .map_or(&[], |list| list.as_slice())
        }
        #[cfg(not(feature = "dense-uses"))]
        self.ssas
            .items
            .get(raw)
            .and_then(|item| item.as_ref())
            .map_or(&[], |info| info.uses.as_slice())
    }

    #[inline]
    pub(crate) fn live_ssa(&self, value: SSAValue) -> bool {
        #[cfg(feature = "dense-uses")]
        {
            let live = self.reverse.live(Id::from(value).raw());
            debug_assert_eq!(live, value.get_info(self).is_some());
            live
        }
        #[cfg(not(feature = "dense-uses"))]
        value.get_info(self).is_some()
    }

    #[inline]
    pub(crate) fn list_mut(&mut self, value: SSAValue) -> Option<&mut List> {
        #[cfg(feature = "dense-uses")]
        {
            let raw = Id::from(value).raw();
            self.reverse.live(raw).then(|| &mut self.reverse.lists[raw])
        }
        #[cfg(not(feature = "dense-uses"))]
        self.ssas
            .get_mut(value)?
            .as_mut()
            .map(|info| &mut info.uses)
    }

    /// Allocate an SSA slot. A slot whose data is `None` stays unavailable
    /// until [`bind_ssa`](Self::bind_ssa) fills it.
    pub(crate) fn allocate_ssa(
        &mut self,
        f: impl FnOnce(SSAValue) -> Option<SSAInfo<L>>,
    ) -> SSAValue {
        let id = self.ssas.alloc_with_id(f);
        #[cfg(feature = "dense-uses")]
        self.reverse.push(List::new(), self.ssas[id].is_none());
        id
    }

    /// Fill a slot allocated empty by [`allocate_ssa`](Self::allocate_ssa).
    ///
    /// # Panics
    /// Panics if the slot does not exist.
    pub(crate) fn bind_ssa(&mut self, value: SSAValue, info: SSAInfo<L>) {
        let slot = self
            .ssas
            .get_mut(value)
            .expect("bound SSA value has an arena slot");
        debug_assert!(slot.data.is_none(), "{value} is already bound");
        slot.data = Some(info);
        #[cfg(feature = "dense-uses")]
        self.reverse.bind(Id::from(value).raw());
    }

    pub(crate) fn delete_ssa(&mut self, value: impl Into<SSAValue>) {
        let value = value.into();
        if self.ssas.delete(value) {
            #[cfg(feature = "dense-uses")]
            self.reverse.hide(Id::from(value).raw());
        }
    }

    /// Mark a slot available in the dense index alone, leaving the arena as
    /// it is, so tests can check that verification notices the drift.
    #[cfg(all(test, feature = "dense-uses"))]
    pub(crate) fn desync_reverse_liveness(&mut self, value: SSAValue) {
        self.reverse.bind(Id::from(value).raw());
    }

    /// Install one derived list per SSA slot from `base` on, tombstones
    /// included. The lists below `base` are kept: an incremental derivation
    /// only starts past slots whose lists are already installed, which a
    /// builder session carries through untouched. Finalization only.
    pub(crate) fn install_uses(&mut self, base: usize, lists: Vec<List>) {
        assert_eq!(base + lists.len(), self.ssas.len());
        #[cfg(feature = "dense-uses")]
        if base == 0 {
            self.reverse = Reverse::new(&mut self.ssas, lists);
        } else {
            assert!(self.reverse.lists.len() >= base);
            self.reverse.truncate(base);
            for (item, list) in self.ssas.items[base..].iter().zip(lists) {
                self.reverse.push(list, item.deleted() || item.is_none());
            }
        }
        #[cfg(not(feature = "dense-uses"))]
        for (item, uses) in self.ssas.items[base..].iter_mut().zip(lists) {
            if let Some(info) = item.data.as_mut() {
                info.uses = uses;
            }
        }
    }

    /// The installed list of a live value, to splice in uses an incremental
    /// derivation found. Unlike [`list_mut`](Self::list_mut) it does not
    /// count as a write to the SSA arena. Finalization only.
    ///
    /// # Panics
    /// Panics if the value is not live.
    pub(crate) fn installed_uses_mut(&mut self, value: SSAValue) -> &mut List {
        let raw = Id::from(value).raw();
        #[cfg(feature = "dense-uses")]
        {
            assert!(self.reverse.live(raw), "a recorded value is live");
            &mut self.reverse.lists[raw]
        }
        #[cfg(not(feature = "dense-uses"))]
        &mut self.ssas.items[raw]
            .data
            .as_mut()
            .expect("a recorded value is live")
            .uses
    }
}

#[cfg(all(test, feature = "dense-uses"))]
#[test]
fn appended_slots_track_pending_values() {
    let mut index = Reverse {
        lists: vec![List::new(); 4096],
        unavailable: Vec::new(),
    };
    index.push(List::new(), true);
    index.push(List::new(), false);
    assert!(index.live(4095));
    assert!(!index.live(4096));
    assert!(index.live(4097));
    assert!(!index.live(4098));
    index.bind(4096);
    assert!(index.live(4096));
}

#[cfg(all(test, feature = "dense-uses"))]
#[test]
fn truncated_slots_start_available() {
    let mut index = Reverse::default();
    for _ in 0..130 {
        index.push(List::new(), true);
    }
    index.truncate(65);
    index.push(List::new(), false);
    index.push(List::new(), false);
    assert!(!index.live(64));
    assert!(index.live(65));
    assert!(index.live(66));
    index.truncate(64);
    index.push(List::new(), false);
    assert!(index.live(64));
}
