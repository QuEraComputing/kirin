//! Direct offsets into the current use lists. Positions are a checked cache,
//! never an alternative authority for what the statement actually reads.
use crate::{Id, Use};
use rustc_hash::FxHashMap;

#[derive(Clone, Debug, Default)]
pub(crate) struct Positions {
    // Sparse tails share the overflow map. Promote the first two operand
    // columns together only when enough statement sites need offsets.
    statements: usize,
    narrow: usize,
    pub(super) tracking: super::tracking::Tracking,
    pairs: Vec<[u32; 2]>,
    other: FxHashMap<Use, usize>,
}

use super::PROMOTE;
const MISSING: u32 = u32::MAX;

impl Positions {
    #[cfg(test)]
    pub(crate) fn pair_capacity(&self) -> usize {
        self.pairs.capacity()
    }

    #[cfg(test)]
    pub(crate) fn other_len(&self) -> usize {
        self.other.len()
    }

    pub(crate) fn new(statements: usize) -> Self {
        Self {
            statements,
            ..Self::default()
        }
    }

    // Avoid allocating an arena-sized array for a few scattered sites.
    // After promotion stay flat until the next full derivation.
    #[cold]
    fn grow(&mut self, raw: usize) {
        let size = self.statements.max(raw + 1);
        if self.pairs.capacity() < size {
            self.pairs
                .reserve_exact((size - self.pairs.len()).max(self.pairs.len() / 32));
        }
        let promote = self.pairs.is_empty();
        self.pairs.resize(size, [MISSING; 2]);
        if promote {
            self.other.retain(|&site, &mut pos| {
                if let Some((stmt, column)) = Self::key(site) {
                    self.pairs[stmt][column] = pos as u32;
                    false
                } else {
                    true
                }
            });
            self.other.shrink_to_fit();
        }
    }

    #[inline]
    fn key(site: Use) -> Option<(usize, usize)> {
        match site {
            Use::StatementOperand { stmt, index } if index < 2 => {
                Some((Id::from(stmt).raw(), index))
            }
            _ => None,
        }
    }

    #[inline]
    pub(crate) fn get(&self, site: Use) -> Option<usize> {
        if let Some((raw, index)) = Self::key(site)
            && let Some(pair) = self.pairs.get(raw)
        {
            let position = pair[index];
            return (position != MISSING).then_some(position as usize);
        }
        self.other.get(&site).copied()
    }

    #[inline]
    pub(crate) fn put(&mut self, site: Use, position: usize) {
        if let Some((raw, index)) = Self::key(site) {
            if position >= MISSING as usize {
                self.forget(site);
                return;
            }
            if let Some(pair) = self.pairs.get_mut(raw) {
                pair[index] = position as u32;
            } else {
                self.insert_narrow(site, raw, index, position);
            }
        } else {
            self.other.insert(site, position);
        }
    }

    // Keep allocation and sparse insertion out of pair updates.
    #[inline(never)]
    fn insert_narrow(&mut self, site: Use, raw: usize, index: usize, position: usize) {
        self.statements = self.statements.max(raw + 1);
        if self.pairs.is_empty() && self.narrow < self.statements / 8 {
            self.narrow += usize::from(self.other.insert(site, position).is_none());
            return;
        }
        self.grow(raw);
        self.pairs[raw][index] = position as u32;
    }

    #[inline]
    pub(crate) fn forget(&mut self, site: Use) {
        if let Some((raw, index)) = Self::key(site) {
            if let Some(pair) = self.pairs.get_mut(raw) {
                pair[index] = MISSING;
            } else if self.other.remove(&site).is_some() {
                self.narrow -= 1;
            }
        } else {
            self.other.remove(&site);
        }
    }

    #[inline]
    pub(crate) fn active(&self, raw: usize) -> bool {
        self.tracking.active(raw)
    }

    // Clear the cached offset only after checking the whole site. A stale
    // offset must leave both lists untouched for the search fallback.
    #[inline]
    pub(super) fn take_tail(&mut self, uses: &[Use], site: Use) -> Option<usize> {
        if let Some((stmt, index)) = Self::key(site)
            && let Some(pair) = self.pairs.get_mut(stmt)
        {
            let pos = pair[index] as usize;
            if (PROMOTE..MISSING as usize).contains(&pos) && uses.get(pos) == Some(&site) {
                pair[index] = MISSING;
                return Some(pos);
            }
            return None;
        }
        self.take_sparse_tail(uses, site)
    }

    #[inline(never)]
    fn take_sparse_tail(&mut self, uses: &[Use], site: Use) -> Option<usize> {
        let pos = self.other.get(&site).copied()?;
        if pos < PROMOTE || uses.get(pos) != Some(&site) {
            return None;
        }
        self.forget(site);
        Some(pos)
    }

    #[inline]
    pub(crate) fn record(&mut self, raw: usize, uses: &[Use], from: usize) {
        let Some(start) = self.tracking.start(raw, uses.len(), from) else {
            return;
        };
        for (index, &site) in uses.iter().enumerate().skip(start) {
            self.put(site, index);
        }
    }
}
