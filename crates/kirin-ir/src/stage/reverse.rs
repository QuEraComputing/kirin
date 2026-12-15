//! Reverse lists are addressed by SSA slot. A finalized stage is the only
//! owner of the dense lists. The builder still has its own inline metadata.
#[cfg(feature = "dense-uses")]
use crate::{Arena, Id};
use crate::{Dialect, GetInfo, SSAInfo, SSAValue, StageInfo, Use};
use smallvec::SmallVec;

pub(crate) type List = SmallVec<[Use; 2]>;

#[cfg(feature = "dense-uses")]
#[derive(Clone, Debug, Default)]
pub(crate) struct Reverse {
    pub(crate) lists: Vec<List>,
    // Missing words denote all live slots. This also covers freshly parsed
    // programs without tombstones. Pending results are unavailable until bound.
    unavailable: Vec<u64>,
}

#[cfg(feature = "dense-uses")]
impl Reverse {
    pub(crate) fn new(
        ssas: &mut Arena<SSAValue, Option<SSAInfo<impl Dialect>>>,
        lists: Vec<List>,
    ) -> Self {
        assert_eq!(ssas.len(), lists.len());
        // Arena::map_live can reuse the builder's larger allocation. Keeping
        // it after splitting the lists would pay for their storage twice.
        ssas.items.shrink_to_fit();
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
    pub(crate) fn live(&self, raw: usize) -> bool {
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

    pub(crate) fn bind(&mut self, value: SSAValue) {
        let raw = Id::from(value).raw();
        self.unavailable[raw / 64] &= !(1 << (raw % 64));
    }

    // Keep growth geometric without doubling either newly installed arena.
    fn reserve_slot<T>(slots: &mut Vec<T>) {
        if slots.len() == slots.capacity() {
            slots.reserve_exact((slots.len() / 32).max(8));
        }
    }

    fn push(&mut self, pending: bool) {
        let raw = self.lists.len();
        Self::reserve_slot(&mut self.lists);
        self.lists.push(List::new());
        if pending {
            self.hide(raw);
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

    pub(crate) fn allocate_ssa(
        &mut self,
        f: impl FnOnce(SSAValue) -> Option<SSAInfo<L>>,
    ) -> SSAValue {
        #[cfg(feature = "dense-uses")]
        Reverse::reserve_slot(&mut self.ssas.items);
        let id = self.ssas.alloc_with_id(f);
        #[cfg(feature = "dense-uses")]
        self.reverse.push(self.ssas[id].is_none());
        id
    }

    pub(crate) fn delete_ssa(&mut self, value: impl Into<SSAValue>) {
        let value = value.into();
        if self.ssas.delete(value) {
            #[cfg(feature = "dense-uses")]
            self.reverse.hide(Id::from(value).raw());
        }
    }
}

#[cfg(all(test, feature = "dense-uses"))]
#[test]
fn appending_one_slot_does_not_double_a_large_list_arena() {
    let mut index = Reverse {
        lists: vec![List::new(); 4096],
        unavailable: Vec::new(),
    };
    index.push(true);
    assert!((4097..=4352).contains(&index.lists.capacity()));
    assert!(index.live(4095));
    assert!(!index.live(4096));
    assert!(!index.live(4097));
}
