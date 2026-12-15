use super::{PREFIX, PROMOTE, Positions};
use crate::Use;

pub(super) type List = smallvec::SmallVec<[Use; 2]>;

#[inline(always)]
pub(crate) fn remove_linear(uses: &mut List, site: Use) {
    if uses.last() == Some(&site) {
        uses.pop();
    } else if let Some(pos) = uses.iter().position(|u| *u == site) {
        uses.swap_remove(pos);
    }
}

impl Positions {
    #[inline]
    pub(crate) fn remove(&mut self, raw: usize, uses: &mut List, site: Use) {
        // Offsets >= PROMOTE are always indexed. Swapping within that tail
        // cannot affect the optional band or cross the low watermark.
        if uses.len() > PROMOTE {
            if let Some(pos) = self.take_tail(uses, site) {
                uses.swap_remove(pos);
                if let Some(&moved) = uses.get(pos) {
                    self.put(moved, pos);
                }
                return;
            }
        } else if uses.len() < PROMOTE && !self.active(raw) {
            return remove_linear(uses, site);
        }
        self.remove_other(raw, uses, site);
    }

    fn remove_other(&mut self, raw: usize, uses: &mut List, site: Use) {
        if uses.len() >= PROMOTE && !self.active(raw) {
            // An edit can push a list above the watermark for a single
            // round trip. Only pay to backfill once a search is needed.
            if uses.len() == PROMOTE && uses.last() == Some(&site) {
                return remove_linear(uses, site);
            }
            self.promote(raw, &uses[..PROMOTE]);
        }
        let Some(pos) = self
            .get(site)
            .filter(|&p| uses.get(p) == Some(&site))
            .or_else(|| uses.iter().position(|u| *u == site))
        else {
            return;
        };
        uses.swap_remove(pos);
        self.forget(site);
        if uses.len() == PREFIX {
            self.tracking.deactivate(raw);
        }
        if let Some(&moved) = uses.get(pos) {
            if pos < PREFIX {
                self.forget(moved);
            } else {
                self.put(moved, pos);
            }
        }
    }

    #[cold]
    fn promote(&mut self, raw: usize, uses: &[Use]) {
        self.record(raw, uses, 0);
    }
}
