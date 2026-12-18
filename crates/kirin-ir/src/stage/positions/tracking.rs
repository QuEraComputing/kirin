//! The activation bit is history, never part of the serialized IR. A fresh
//! derivation starts lists in the transition band without an index.
//! The bit governs offsets 32..64 only. Earlier offsets are never
//! indexed. Later offsets have a checked hint whenever representable.
pub(crate) const PROMOTE: usize = 64;
pub(crate) const PREFIX: usize = 32;

#[derive(Clone, Debug, Default)]
pub(super) struct Tracking(Vec<u64>);

impl Tracking {
    #[inline]
    pub(super) fn active(&self, raw: usize) -> bool {
        self.0
            .get(raw / 64)
            .is_some_and(|w| w & (1 << (raw % 64)) != 0)
    }

    #[inline]
    pub(super) fn deactivate(&mut self, raw: usize) {
        if let Some(word) = self.0.get_mut(raw / 64) {
            *word &= !(1 << (raw % 64));
        }
    }

    // On promotion the previously unindexed tail needs backfilling. On a
    // bulk shrink the caller has already forgotten the entire old tail.
    #[inline]
    pub(super) fn start(&mut self, raw: usize, len: usize, from: usize) -> Option<usize> {
        if len <= PREFIX {
            self.deactivate(raw);
            return None;
        }
        if self.active(raw) {
            return Some(from.max(PREFIX));
        }
        if len < PROMOTE {
            return None;
        }
        if raw / 64 >= self.0.len() {
            self.0.resize(raw / 64 + 1, 0);
        }
        self.0[raw / 64] |= 1 << (raw % 64);
        Some(PREFIX)
    }
}
