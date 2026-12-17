use crate::Dialect;
use std::hash::Hash;
use std::num::NonZeroU32;

/// An arena slot. The public index and serialized value are zero-based.
/// Internally the slot is offset by one so `Option<Id>` fits in four bytes.
///
/// An arena can hold at most `u32::MAX` slots, including tombstones.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Id(#[cfg_attr(feature = "serde", serde(with = "wire"))] NonZeroU32);

impl Id {
    /// The largest number of slots an arena can hold.
    pub const MAX_SLOTS: usize = u32::MAX as usize;

    pub(crate) fn try_from_raw(raw: usize) -> Option<Self> {
        let index = u32::try_from(raw).ok()?;
        NonZeroU32::new(index.checked_add(1)?).map(Self)
    }

    pub(crate) fn from_raw(raw: usize) -> Self {
        Self::try_from_raw(raw).expect("arena exhausted its 32-bit ID space")
    }

    /// The slot at `raw` of a slot vector whose every slot was allocated
    /// through [`Self::from_raw`], so the bound was already checked. Skips the
    /// release-mode check; an out-of-range index saturates instead of wrapping.
    pub(crate) fn from_allocated(raw: usize) -> Self {
        debug_assert!(raw < Self::MAX_SLOTS, "arena exhausted its 32-bit ID space");
        Self(NonZeroU32::MIN.saturating_add(raw as u32))
    }

    /// Return the zero-based index for this slot.
    #[inline]
    pub fn raw(self) -> usize {
        (self.0.get() - 1) as usize
    }
}

impl std::fmt::Debug for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Id").field(&self.raw()).finish()
    }
}

// Keep the original Serde data model, including the Id newtype around usize.
#[cfg(feature = "serde")]
mod wire {
    use super::{Id, NonZeroU32};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(
        id: &NonZeroU32,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        Id(*id).raw().serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<NonZeroU32, D::Error> {
        let raw = usize::deserialize(deserializer)?;
        Id::try_from_raw(raw)
            .map(|id| id.0)
            .ok_or_else(|| serde::de::Error::custom("arena index exceeds 32-bit ID space"))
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
    use super::*;

    #[test]
    fn raw_indices_are_zero_based_and_never_wrap() {
        let first = Id::from_raw(0);
        let last = Id::from_raw(Id::MAX_SLOTS - 1);
        assert_eq!(first.raw(), 0);
        assert_eq!(format!("{first:?}"), "Id(0)");
        assert!(first < last);
        assert_eq!(last.raw(), Id::MAX_SLOTS - 1);
        assert_eq!(Id::try_from_raw(Id::MAX_SLOTS), None);
        assert_eq!(Id::try_from_raw(usize::MAX), None);
    }

    #[test]
    fn allocated_slots_skip_the_bound_check_but_agree() {
        assert_eq!(size_of::<Option<Id>>(), 4);
        for i in [0, 1, Id::MAX_SLOTS - 1] {
            assert_eq!(Id::from_allocated(i), Id::from_raw(i));
        }
    }

    #[test]
    #[should_panic(expected = "arena exhausted its 32-bit ID space")]
    fn exhaustion_panics_even_in_release_builds() {
        Id::from_raw(Id::MAX_SLOTS);
    }
}
