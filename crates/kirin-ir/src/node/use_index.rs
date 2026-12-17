//! The reverse index for one SSA value. A slot identifies a use, so two
//! operands reading the same value remain distinct. Both representations
//! expose the same sequence, including after swap removal.

use super::Use;
use smallvec::SmallVec;
use std::collections::HashSet;

type Sites = SmallVec<[Use; 2]>;

#[derive(Clone)]
pub(crate) enum UseIndex {
    Linear(Sites),
    // High fan-out lists already live on the heap. Reuse that allocation
    // and let the counter and map pointer share space with the inline case.
    #[cfg(feature = "indexed-uses")]
    Adaptive {
        sites: Vec<Use>,
        scans: u8,
        positions: Option<Box<rustc_hash::FxHashMap<Use, usize>>>,
    },
}

impl Default for UseIndex {
    fn default() -> Self {
        Self::Linear(Sites::new())
    }
}

impl Eq for UseIndex {}

impl PartialEq for UseIndex {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl std::fmt::Debug for UseIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_slice().fmt(f)
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for UseIndex {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_slice().serialize(serializer)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for UseIndex {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Sites::deserialize(deserializer).map(Self::Linear)
    }
}

impl UseIndex {
    pub(crate) fn as_slice(&self) -> &[Use] {
        match self {
            Self::Linear(sites) => sites,
            #[cfg(feature = "indexed-uses")]
            Self::Adaptive { sites, .. } => sites,
        }
    }

    // Bulk reordering invalidates positions. Leave rebuilding to the next
    // series of removals, just as for a fresh list.
    fn linear(&mut self) -> &mut Sites {
        #[cfg(feature = "indexed-uses")]
        if let Self::Adaptive { sites, .. } = self {
            *self = Self::Linear(Sites::from_vec(std::mem::take(sites)));
        }
        match self {
            Self::Linear(sites) => sites,
            #[cfg(feature = "indexed-uses")]
            Self::Adaptive { .. } => unreachable!(),
        }
    }

    pub(crate) fn push(&mut self, site: Use) {
        match self {
            Self::Linear(sites) => sites.push(site),
            #[cfg(feature = "indexed-uses")]
            Self::Adaptive {
                sites, positions, ..
            } => {
                if let Some(map) = positions
                    && map.insert(site, sites.len()).is_some()
                {
                    // Keep corrupt duplicates visible to verification.
                    *positions = None;
                }
                sites.push(site);
            }
        }
    }

    pub(crate) fn extend(&mut self, sites: &[Use]) {
        if !sites.is_empty() {
            self.linear().extend_from_slice(sites);
        }
    }

    /// Remove one occurrence and preserve swap-remove order.
    pub(crate) fn remove(&mut self, site: Use) {
        #[cfg(feature = "indexed-uses")]
        if self.as_slice().len() >= 256 {
            if let Self::Linear(sites) = self {
                *self = Self::Adaptive {
                    sites: std::mem::take(sites).into_vec(),
                    scans: 0,
                    positions: None,
                };
            }
            if let Self::Adaptive {
                sites,
                scans,
                positions,
            } = self
            {
                // Defer hashing the whole list until repeated scans justify it.
                if *scans == 16 {
                    *scans = 0;
                    let map: rustc_hash::FxHashMap<_, _> =
                        sites.iter().enumerate().map(|(i, &s)| (s, i)).collect();
                    // Fall back to scanning a malformed list with repeated slots.
                    if map.len() == sites.len() {
                        *positions = Some(Box::new(map));
                    }
                }
                if let Some(map) = positions {
                    if let Some(i) = map.remove(&site) {
                        sites.swap_remove(i);
                        if let Some(&moved) = sites.get(i) {
                            map.insert(moved, i);
                        }
                    }
                } else {
                    *scans += 1;
                    if let Some(i) = sites.iter().position(|&s| s == site) {
                        sites.swap_remove(i);
                    }
                }
                return;
            }
        }
        let sites = self.linear();
        if let Some(i) = sites.iter().position(|&s| s == site) {
            sites.swap_remove(i);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.linear().clear();
    }

    /// A bulk substitution snapshots a subset of the list. Preserve survivor order.
    pub(crate) fn remove_selected(&mut self, sites: &[Use]) {
        if sites.len() == self.as_slice().len() {
            self.clear();
        } else if !sites.is_empty() {
            let selected: HashSet<_> = sites.iter().copied().collect();
            self.linear().retain(|site| !selected.contains(site));
        }
    }

    /// Incremental finalization puts new operands before trailing yields.
    pub(crate) fn insert_operands(&mut self, operands: Vec<Use>) {
        let sites = self.linear();
        let trailing = sites
            .iter()
            .rev()
            .take_while(|u| matches!(u, Use::DiGraphYield { .. }))
            .count();
        sites.insert_many(sites.len() - trailing, operands);
    }

    pub(crate) fn valid_positions(&self) -> bool {
        #[cfg(feature = "indexed-uses")]
        if let Self::Adaptive {
            sites,
            positions: Some(map),
            ..
        } = self
        {
            return map.len() == sites.len()
                && sites
                    .iter()
                    .enumerate()
                    .all(|(i, site)| map.get(site) == Some(&i));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Id, Statement};

    fn site(index: usize) -> Use {
        Use::StatementOperand {
            stmt: Statement::from(Id::from(crate::TestSSAValue(0))),
            index,
        }
    }

    fn many() -> UseIndex {
        let mut uses = UseIndex::default();
        for i in 0..1024 {
            uses.push(site(i));
        }
        for i in 0..32 {
            uses.remove(site(i));
        }
        #[cfg(feature = "indexed-uses")]
        assert!(matches!(
            uses,
            UseIndex::Adaptive {
                positions: Some(_),
                ..
            }
        ));
        uses
    }

    #[test]
    fn duplicate_slots_are_preserved_and_removed_one_at_a_time() {
        let mut uses = many();
        uses.push(site(100));
        for i in 32..64 {
            uses.remove(site(i));
        }
        let count = |u: &UseIndex| u.as_slice().iter().filter(|&&s| s == site(100)).count();
        assert_eq!(count(&uses), 2);
        uses.remove(site(100));
        assert_eq!(count(&uses), 1);
        uses.remove(site(100));
        assert_eq!(count(&uses), 0);
        assert!(uses.valid_positions());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_keeps_the_sequence_and_rebuilds_positions_lazily() {
        let mut uses = many();
        let json = serde_json::to_string(&uses).unwrap();
        assert_eq!(json, serde_json::to_string(uses.as_slice()).unwrap());
        let mut decoded: UseIndex = serde_json::from_str(&json).unwrap();
        assert_eq!(uses, decoded);
        #[cfg(feature = "indexed-uses")]
        assert!(matches!(decoded, UseIndex::Linear(_)));
        for i in 32..64 {
            uses.remove(site(i));
            decoded.remove(site(i));
        }
        assert_eq!(uses, decoded);
        assert!(decoded.valid_positions());
        #[cfg(feature = "indexed-uses")]
        assert!(matches!(
            decoded,
            UseIndex::Adaptive {
                positions: Some(_),
                ..
            }
        ));
    }
}
