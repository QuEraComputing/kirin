//! The per-stage switch around [`Positions`]. Every use-list edit goes
//! through [`UseIndex`], so call sites never branch on the policy. A disabled
//! index holds no table and keeps the plain list operations.
use super::removal::{List, remove_linear};
use super::{PREFIX, PROMOTE, Positions};
use crate::{Dialect, Id, Mismatch, SSAValue, StageInfo, Use};
use rustc_hash::FxHashSet;

#[derive(Clone, Debug, Default)]
pub(crate) struct UseIndex(Option<Box<Positions>>);

impl UseIndex {
    #[inline]
    pub(crate) fn remove(&mut self, raw: usize, uses: &mut List, site: Use) {
        match self.0.as_deref_mut() {
            Some(positions) if uses.len() > PREFIX => positions.remove(raw, uses, site),
            _ => remove_linear(uses, site),
        }
    }

    #[inline]
    pub(crate) fn push(&mut self, raw: usize, uses: &mut List, site: Use) {
        let pos = uses.len();
        uses.push(site);
        if let Some(positions) = self.0.as_deref_mut()
            && (pos >= PROMOTE || (pos >= PREFIX && positions.active(raw)))
        {
            positions.put(site, pos);
        }
    }

    /// Drop `removed` (a subset of `uses`) and keep the order of the rest.
    /// Only entries from the first removed offset onward move, so only their
    /// offsets are forgotten and recorded again.
    pub(crate) fn retain(&mut self, raw: usize, uses: &mut List, removed: &[Use]) {
        if removed.is_empty() {
            return;
        }
        let first = if removed.len() == uses.len() {
            self.forget_from(uses, 0);
            uses.clear();
            0
        } else {
            let removed: FxHashSet<Use> = removed.iter().copied().collect();
            if self.0.is_none() {
                uses.retain(|site| !removed.contains(site));
                return;
            }
            // Only the cache needs the first removed offset.
            let first = uses
                .iter()
                .position(|site| removed.contains(site))
                .unwrap_or(uses.len());
            self.forget_from(uses, first);
            uses.retain(|site| !removed.contains(site));
            first
        };
        if let Some(positions) = self.0.as_deref_mut() {
            positions.record(raw, uses, first);
        }
    }

    pub(crate) fn extend(&mut self, raw: usize, uses: &mut List, moved: &[Use]) {
        let from = uses.len();
        uses.extend(moved.iter().copied());
        if let Some(positions) = self.0.as_deref_mut() {
            positions.record(raw, uses, from);
        }
    }

    /// Drop the cached offset of `site`, whose value has been deleted.
    #[inline]
    pub(crate) fn forget(&mut self, site: Use) {
        if let Some(positions) = self.0.as_deref_mut() {
            positions.forget(site);
        }
    }

    fn forget_from(&mut self, uses: &[Use], first: usize) {
        if let Some(positions) = self.0.as_deref_mut() {
            // Offsets below PREFIX are never indexed.
            for &site in uses.iter().skip(first.max(PREFIX)) {
                positions.forget(site);
            }
        }
    }

    /// Append a [`Mismatch::PositionCache`] for every cached offset that
    /// disagrees with `uses` or with the indexing policy.
    pub(crate) fn verify(&self, value: SSAValue, uses: &[Use], out: &mut Vec<Mismatch>) {
        let Some(positions) = self.0.as_deref() else {
            return;
        };
        let active = positions.active(Id::from(value).raw());
        if active && uses.len() <= PREFIX {
            out.push(Mismatch::PositionCache { value, site: None });
        }
        for (expected, &site) in uses.iter().enumerate() {
            let indexed = expected >= PROMOTE || (active && expected >= PREFIX);
            if positions.get(site) != indexed.then_some(expected) && expected < u32::MAX as usize {
                out.push(Mismatch::PositionCache {
                    value,
                    site: Some(site),
                });
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn cache(&self) -> &Positions {
        self.0.as_deref().expect("use positions are enabled")
    }

    #[cfg(test)]
    pub(crate) fn cache_mut(&mut self) -> &mut Positions {
        self.0.as_deref_mut().expect("use positions are enabled")
    }
}

impl<L: Dialect> StageInfo<L> {
    /// Turn the reverse-use position cache of this stage on or off.
    ///
    /// The cache speeds up repeated operand replacement on values with many
    /// uses: removing one use no longer searches the value's use list. It
    /// costs memory and slows one-off edits, so it is off by default and
    /// chosen per stage. Enabling it indexes the current use lists. The
    /// setting survives [`with_builder`](Self::with_builder) and `Clone`, but
    /// is not serialized: a deserialized stage starts with the cache off.
    /// Use lists and their order are the same either way.
    ///
    /// Turning the cache on rebuilds it, at a cost proportional to the
    /// stage's total uses, and every `with_builder` call rebuilds it again
    /// while it is on. Nothing in the workspace (the rewrite driver,
    /// `kirin-database`) turns it on, so a caller that enables it for a burst
    /// of edits should restore the previous setting afterwards.
    pub fn set_use_positions(&mut self, enabled: bool) {
        if enabled == self.use_positions() {
            return;
        }
        self.positions.0 = None;
        if !enabled {
            return;
        }
        let mut positions = Positions::new(self.nodes.statements.len());
        for (raw, item) in self.ssas.items.iter().enumerate() {
            if let Some(info) = item.data.as_ref().filter(|_| !item.deleted()) {
                positions.record(raw, info.uses(), 0);
            }
        }
        self.positions.0 = Some(Box::new(positions));
    }

    /// Whether the reverse-use position cache is on. See
    /// [`set_use_positions`](Self::set_use_positions).
    pub fn use_positions(&self) -> bool {
        self.positions.0.is_some()
    }
}
