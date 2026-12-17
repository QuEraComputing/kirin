use crate::Dialect;
use std::hash::Hash;
use std::num::NonZeroU32;

/// A zero-based arena slot, stored as `index + 1` in a [`NonZeroU32`] so that
/// `Option<Id>` (and every `Option` of an identifier wrapping it) stays four
/// bytes. Slots `0..u32::MAX` are representable; allocating slot `u32::MAX`
/// panics before insertion. Raw indices and serialized IDs keep their
/// zero-based usize format.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Id(#[cfg_attr(feature = "serde", serde(with = "wire"))] pub(crate) NonZeroU32);

// Preserve the zero-based numeric representation of the original usize
// newtype even for binary serializers that distinguish integer widths.
#[cfg(feature = "serde")]
mod wire {
    use super::{Id, NonZeroU32};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(slot: &NonZeroU32, serializer: S) -> Result<S::Ok, S::Error> {
        Id(*slot).raw().serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NonZeroU32, D::Error> {
        Id::try_new(usize::deserialize(deserializer)?)
            .map(|id| id.0)
            .ok_or_else(|| serde::de::Error::custom("arena slot exceeds u32::MAX - 1"))
    }
}

impl Id {
    /// The largest number of slots an arena can hold.
    pub const MAX_SLOTS: usize = u32::MAX as usize;

    /// The slot `index`, or `None` if it is not below [`Self::MAX_SLOTS`].
    pub(crate) fn try_new(index: usize) -> Option<Self> {
        let index = u32::try_from(index).ok()?;
        index.checked_add(1).and_then(NonZeroU32::new).map(Self)
    }

    /// # Panics
    /// Panics if `index` is not below [`Self::MAX_SLOTS`].
    pub(crate) fn new(index: usize) -> Self {
        Self::try_new(index).expect("arena slot exceeds u32::MAX - 1")
    }

    /// The slot at `index` of a slot vector whose every slot was allocated
    /// through [`Self::new`], so the bound was already checked. Skips the
    /// release-mode check; an out-of-range index saturates instead of wrapping.
    pub(crate) fn from_allocated(index: usize) -> Self {
        debug_assert!(index < Self::MAX_SLOTS, "arena slot exceeds u32::MAX - 1");
        Self(NonZeroU32::MIN.saturating_add(index as u32))
    }

    /// Return the zero-based index for slice access.
    #[inline]
    pub fn raw(self) -> usize {
        (self.0.get() - 1) as usize
    }
}

// Id(slot) with the zero-based slot, matching the identifier! macro, instead
// of the stored `slot + 1`.
impl std::fmt::Debug for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Id({})", self.raw())
    }
}

pub trait Identifier:
    Sized + Clone + Copy + Hash + std::fmt::Debug + PartialEq + Eq + From<Id> + Into<Id>
{
}

/// Look up the info a node id points at.
///
/// Read-only. Mutable lookup lives in the crate-private [`GetInfoMut`], because
/// modifying nodes from outside kirin-ir should exclusively be done using
/// [`Rewriter`](crate::Rewriter). In other words, outside this crate, IR is
/// read through this trait [`GetInfo`] and written through the `Rewriter`.
pub trait GetInfo<L: Dialect>: std::fmt::Debug {
    type Info;
    /// Get a reference to the context info for the given node pointer.
    fn get_info<'a>(&self, stage: &'a crate::StageInfo<L>) -> Option<&'a Self::Info>;
    /// Get a reference to the context info for the given node pointer, panicking if not found.
    fn expect_info<'a>(&self, stage: &'a crate::StageInfo<L>) -> &'a Self::Info {
        self.get_info(stage).unwrap_or_else(|| {
            panic!(
                "Expected to find info for ID {:?} in stage, but none was found.",
                self
            )
        })
    }
}

/// Mutable node lookup, the write half of [`GetInfo`].
///
/// Crate-private: reaching a node's info mutably bypasses every guarantee the
/// mutation layer makes given that there is no maintenance of the derived mirrors.
pub(crate) trait GetInfoMut<L: Dialect>: GetInfo<L> {
    /// Get a mutable reference to the context info for the given node pointer.
    fn get_info_mut<'a>(&self, stage: &'a mut crate::StageInfo<L>) -> Option<&'a mut Self::Info>;
}

#[macro_export(local_inner_macros)]
macro_rules! identifier {
    ($(#[$attr:meta])* struct $name:ident) => {
        $(#[$attr])*
        #[derive(Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        pub struct $name(pub(crate) $crate::Id);

        // Name(id) instead of the default Name(Id(id))
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::write!(f, "{}({})", std::stringify!($name), self.0.raw())
            }
        }

        impl From<$crate::Id> for $name {
            fn from(value: $crate::Id) -> Self {
                Self(value)
            }
        }

        impl From<$name> for $crate::Id {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl $crate::Identifier for $name {}
    };
}

#[cfg(test)]
mod tests {
    use super::Id;

    #[test]
    fn full_slot_range_round_trips() {
        assert_eq!(size_of::<Id>(), 4);
        assert_eq!(size_of::<Option<Id>>(), 4);
        for i in [0, 1, Id::MAX_SLOTS - 1] {
            assert_eq!(Id::new(i).raw(), i);
            assert_eq!(Id::from_allocated(i), Id::new(i));
        }
        assert!(Id::new(0) < Id::new(1));
    }

    #[test]
    fn debug_prints_the_zero_based_slot() {
        assert_eq!(format!("{:?}", Id::new(0)), "Id(0)");
        assert_eq!(format!("{:?}", Id::new(41)), "Id(41)");
        assert_eq!(
            format!("{:?}", Id::new(Id::MAX_SLOTS - 1)),
            format!("Id({})", u32::MAX - 1)
        );
    }

    #[test]
    #[should_panic(expected = "arena slot exceeds u32::MAX - 1")]
    fn never_truncate_an_id() {
        let _ = Id::new(Id::MAX_SLOTS);
    }

    #[test]
    fn try_new_rejects_the_first_unrepresentable_slot() {
        assert_eq!(
            Id::try_new(Id::MAX_SLOTS - 1),
            Some(Id::new(Id::MAX_SLOTS - 1))
        );
        assert_eq!(Id::try_new(Id::MAX_SLOTS), None);
        assert_eq!(Id::try_new(usize::MAX), None);
    }
}
