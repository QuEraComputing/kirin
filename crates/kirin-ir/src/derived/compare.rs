use std::hash::Hash;

use rustc_hash::FxHashMap;

/// Longest unmatched middle that is compared by a quadratic scan instead of
/// a count map. Most metadata lists (use lists, predecessor lists) are tiny.
const SMALL_MIDDLE: usize = 16;

/// Order-insensitive, multiplicity-preserving equality.
///
/// The common prefix and suffix match in place and are skipped; only the
/// differing middle is counted. Rewrites usually reorder a few entries, so
/// that middle is short and is compared without hashing.
///
/// Multiplicity is kept rather than collapsing to a set: a statement can read
/// one value twice (`add %x, %x` is two distinct uses of `%x`), so losing a
/// duplicate is a real defect that a set comparison would hide.
pub(super) fn multiset_eq<T: Copy + Eq + Hash>(a: &[T], b: &[T]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[prefix..], &b[prefix..]);
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[..a.len() - suffix], &b[..b.len() - suffix]);
    if a.is_empty() {
        return true;
    }
    if a.len() <= SMALL_MIDDLE {
        let mut matched = [false; SMALL_MIDDLE];
        return a.iter().all(
            |x| match (0..b.len()).find(|&j| !matched[j] && b[j] == *x) {
                Some(j) => {
                    matched[j] = true;
                    true
                }
                None => false,
            },
        );
    }
    let mut counts: FxHashMap<T, usize> = FxHashMap::default();
    counts.reserve(a.len());
    for entry in a {
        *counts.entry(*entry).or_default() += 1;
    }
    for entry in b {
        match counts.get_mut(entry) {
            Some(count) => {
                *count -= 1;
                if *count == 0 {
                    counts.remove(entry);
                }
            }
            None => return false,
        }
    }
    counts.is_empty()
}

#[cfg(test)]
mod tests {
    use super::multiset_eq;

    #[test]
    fn matching_lists_skip_hashing() {
        #[derive(Clone, Copy, PartialEq, Eq)]
        struct Entry(u8);

        impl std::hash::Hash for Entry {
            fn hash<H: std::hash::Hasher>(&self, _: &mut H) {
                panic!("matching lists should bypass the count map");
            }
        }

        assert!(multiset_eq(&[Entry(1)], &[Entry(1)]));
        let entries = [Entry(1), Entry(2), Entry(1)];
        assert!(multiset_eq(&entries, &entries));

        // A long list differing only in a swapped tail pair leaves a small
        // middle, which is compared without the count map.
        let a: Vec<Entry> = (0..=255).map(Entry).collect();
        let mut b = a.clone();
        b.swap(254, 255);
        assert!(multiset_eq(&a, &b));
        b[255] = Entry(0);
        assert!(!multiset_eq(&a, &b));
    }

    #[test]
    fn ignores_order_but_not_multiplicity() {
        assert!(multiset_eq(&[1, 2, 3], &[3, 1, 2]));
        assert!(multiset_eq::<u8>(&[], &[]));
        // Duplicates are significant: `add %x, %x` is two uses of `%x`.
        assert!(multiset_eq(&[1, 1, 2], &[1, 2, 1]));
        assert!(!multiset_eq(&[1, 1, 2], &[1, 2, 2]));
        assert!(!multiset_eq(&[1, 2], &[1, 2, 2]));
    }

    #[test]
    fn large_middle_uses_counts() {
        let a: Vec<u32> = (0..64).collect();
        let mut b: Vec<u32> = a.iter().rev().copied().collect();
        assert!(multiset_eq(&a, &b));
        b[10] = 0;
        assert!(!multiset_eq(&a, &b));
        // Duplicates in a large middle are still counted.
        let c: Vec<u32> = (0..64).map(|i| i / 2).collect();
        let mut d: Vec<u32> = c.iter().rev().copied().collect();
        assert!(multiset_eq(&c, &d));
        d[0] = 0;
        assert!(!multiset_eq(&c, &d));
    }
}
